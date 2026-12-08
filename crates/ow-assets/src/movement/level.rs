//! Owner: lane H4-MOVEMENT. A loaded scene's collision: every static mesh placement whose component blocks, with the
//! convex and box hulls of its mesh's `RB_BodySetup` placed in the world, plus a census of what was read and what is
//! not yet.
//!
//! AI-assisted (Claude Code). Decision: `docs/decisions/2026-11/2026-11-16-52-*`.
//!
//! - **Which placements collide.** Every placement of [`Scene::placements`], hidden ones included (a hidden helper
//!   keeps its collision, as `tools/prepare_level.py` keeps it), whose component has `CollideActors` and
//!   `BlockActors` both true. The flags are read from the definition store's object, so a flag the component does
//!   not tag takes the class default; `prepare_level.py` reads only the component's own tags and takes an untagged
//!   flag as true, so the two can differ (counted in [`CollisionCensus`]). The owner actor's `bCollideActors` and
//!   `bBlockActors` are not read (the tool does not read them either). UNVERIFIED as the game's collision filter.
//! - **What a placement collides with.** Its mesh's body (`ow_assets::collision::read_body_setup`), each hull's
//!   vertices through the placement's world transform (`frame::component_to_world`, or a collection entry's
//!   matrix and scale, `frame::Affine::from_ue3_matrix`), then made a [`Brush`]. An affine map keeps a hull convex.
//! - **Mesh collision as the mesh asks** (lane V6-MESHCOLL, `collision::static_mesh`): each blocking placement's
//!   line and extent traces use the body's hulls or the mesh's kDOP triangles by the mesh's `UseSimple*Collision`,
//!   the owner's `bCollideComplex` and the component's `BlockZeroExtent` / `BlockNonZeroExtent` (UNVERIFIED there);
//!   a mesh with no body now collides per polygon. `prepare_level.py`'s two named triangle stand-ins are not applied.
//! - **Not yet** (each a census line, none replaced by a guess): the BSP of volume-owned models (their collision is
//!   the volume's aggregate, below), and the live state of dynamic blocking volumes
//!   (`tools/collision_volumes.py` is not ported; their placement in the scene is not read either).
//! - **Terrain** (BL2_MMO fork, decision 2026-12-05-10): each terrain actor's height field ([`crate::terrain`]); each
//!   cell's two triangles become prisms [`TERRAIN_DEPTH`] deep. A terrain that does not read is a census line.
//! - **BSP** (BL2_MMO fork, decision 2026-12-05-12): each level's root model ([`crate::bsp`]); each polygon's triangles
//!   become prisms [`BSP_DEPTH`] deep behind the plane.
//! - **Blocking volumes** (BL2_MMO fork, decision 2026-12-05-13): each static blocking volume's brush aggregate at its
//!   location.

use crate::collision::static_mesh::{MeshCensus, MeshColliders, PlacementBody};
use crate::collision::{BodyCollision, read_body_setup};
use ow_core::{DetMap, NotYet};
use ow_defs::DefStore;
use ow_object::heap::ObjectSpace;
use ow_object::ids::{ObjRef, PropAddr};
use ow_object::prefix::PropertyPrefix;
use ow_object::value::Value;

use super::collide::{Brush, CollisionWorld};
use super::geom::V3;
use crate::placement::{Affine, Placement as FramePlacement, Ue3Matrix, component_to_world};
use crate::scene::{MeshStatus, Pose, Scene};

/// How far below a terrain triangle its collision prism reaches, uu (the host's own value, not the game's).
pub const TERRAIN_DEPTH: f64 = 64.0;

/// How far behind a BSP triangle's plane its collision prism reaches, uu (the host's own value, not the game's).
pub const BSP_DEPTH: f64 = 16.0;

/// The record a `NotYet` of this module names.
pub const RECORD: &str = "docs/decisions/2026-11/2026-11-16-52-host-movement-and-collision-h4.md";

/// What the collision build read and placed, and what it could not.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CollisionCensus {
    /// Every placement of the scene.
    pub placements: usize,
    /// Placements whose component has both flags true, and those with either false.
    pub blocking: usize,
    pub not_blocking: usize,
    /// Of the non-blocking placements: those whose component tags neither flag false itself (the tool would have
    /// kept them, taking an untagged flag as true).
    pub not_blocking_by_class_default: usize,
    /// Placements whose component's flags could not be read (the error text and count).
    pub flags_unreadable: DetMap<String, usize>,
    /// Blocking placements by what their mesh gave.
    pub placed_with_hulls: usize,
    pub mesh_without_body: usize,
    pub mesh_not_decoded: usize,
    pub body_refused: usize,
    pub body_empty: usize,
    pub pose_refused: usize,
    /// Distinct meshes of blocking placements: with a body that decoded, without a body, refused.
    pub meshes_with_body: usize,
    pub meshes_without_body: usize,
    pub meshes_body_refused: DetMap<String, usize>,
    /// Hulls over the distinct decoded bodies, and brushes placed in the world (one per hull per placement).
    pub body_hulls: usize,
    pub brushes: usize,
    /// Brushes by the level their placement belongs to.
    pub brushes_by_level: DetMap<String, usize>,
    /// Hulls that did not become a brush, by reason.
    pub brushes_refused: DetMap<String, usize>,
    /// Terrain (BL2_MMO fork, [`crate::terrain`]): actors read, their cells placed as brushes, and actors refused by
    /// reason.
    pub terrains_read: usize,
    pub terrain_cells: usize,
    pub terrains_refused: DetMap<String, usize>,
    /// BSP (BL2_MMO fork, [`crate::bsp`]): root models read, their triangles placed as prisms, models refused by reason.
    pub bsp_models_read: usize,
    pub bsp_triangles: usize,
    pub bsp_refused: DetMap<String, usize>,
    /// Blocking-family volumes (BL2_MMO fork): placed as blocking, their hulls, not blocking by their flags, dynamic
    /// (left out: Kismet may switch them), refused by reason.
    pub volumes_blocking: usize,
    pub volume_hulls: usize,
    pub volumes_not_blocking: usize,
    pub volumes_dynamic: usize,
    pub volumes_refused: DetMap<String, usize>,
    /// Lane V6-MESHCOLL: what each mesh placement's traces use (`collision::static_mesh`).
    pub mesh: MeshCensus,
    /// The parts no collision is read for yet.
    pub not_yet: Vec<(String, u64, NotYet)>,
}

/// The collision world of a scene and its census.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq)]
pub struct LevelCollision {
    pub world: CollisionWorld,
    pub census: CollisionCensus,
}

/// A body read once per mesh path.
enum BodyState {
    Decoded(BodyCollision),
    NoBody,
    NotDecoded,
    Refused(String),
}

/// Builds the collision of `scene`, reading component flags and bodies through `defs` and `space` (the store and
/// object space the scene was loaded with).
pub fn build(scene: &Scene, defs: &mut DefStore, space: &mut ObjectSpace) -> LevelCollision {
    let mut census = CollisionCensus::default();
    let mut bodies: DetMap<String, BodyState> = DetMap::new();
    let mut brushes = Vec::new();
    // Lane V6-MESHCOLL: the trace bits of the mesh placements' brushes, which come first; later brushes block all.
    let mut masks = Vec::new();
    let mut colliders = MeshColliders::new();
    for (key, placement) in scene.placements.iter() {
        census.placements = census.placements.saturating_add(1);
        let Some(level) = scene.levels.get(key.level as usize) else {
            bump(&mut census.flags_unreadable, "no such level".into());
            continue;
        };
        let flags = defs
            .load_export(space, level.package, key.export, PropertyPrefix::Component)
            .map_err(|e| e.to_string())
            .and_then(|o| Ok((o, read_bool(space, o, "CollideActors")?, read_bool(space, o, "BlockActors")?)));
        let (component, collide, block) = match flags {
            Ok(f) => f,
            Err(e) => {
                bump(&mut census.flags_unreadable, e);
                continue;
            }
        };
        if !(collide && block) {
            census.not_blocking = census.not_blocking.saturating_add(1);
            if !own_flag_false(defs, level.package, key.export) {
                census.not_blocking_by_class_default = census.not_blocking_by_class_default.saturating_add(1);
            }
            continue;
        }
        census.blocking = census.blocking.saturating_add(1);
        if !bodies.contains_key(placement.mesh.as_str()) {
            let state = body_of(scene, defs, &placement.mesh);
            match &state {
                BodyState::Decoded(b) => {
                    census.meshes_with_body = census.meshes_with_body.saturating_add(1);
                    census.body_hulls = census.body_hulls.saturating_add(b.hulls.len());
                }
                BodyState::NoBody => census.meshes_without_body = census.meshes_without_body.saturating_add(1),
                BodyState::Refused(reason) => {
                    bump(&mut census.meshes_body_refused, reason.clone());
                }
                BodyState::NotDecoded => {}
            }
            bodies.insert(placement.mesh.clone(), state);
        }
        // Lane V6-MESHCOLL: the body counts stay as they were (what the mesh's body is); what each trace uses is
        // `collision::static_mesh` (simple hulls or the kDOP triangles, by the mesh's and component's flags).
        let body = match bodies.get(placement.mesh.as_str()) {
            Some(BodyState::Decoded(b)) if b.hulls.is_empty() => {
                census.body_empty = census.body_empty.saturating_add(1);
                PlacementBody::Hulls(&b.hulls)
            }
            Some(BodyState::Decoded(b)) => PlacementBody::Hulls(&b.hulls),
            Some(BodyState::NoBody) => {
                census.mesh_without_body = census.mesh_without_body.saturating_add(1);
                PlacementBody::None
            }
            Some(BodyState::Refused(_)) => {
                census.body_refused = census.body_refused.saturating_add(1);
                PlacementBody::Refused
            }
            Some(BodyState::NotDecoded) | None => {
                census.mesh_not_decoded = census.mesh_not_decoded.saturating_add(1);
                continue;
            }
        };
        let Some(affine) = world_affine(&placement.pose) else {
            census.pose_refused = census.pose_refused.saturating_add(1);
            continue;
        };
        let source = u32::try_from(census.placements - 1).unwrap_or(u32::MAX);
        let placed =
            colliders.place(scene, defs, space, *key, component, &placement.mesh, body, &affine, source, &mut census.mesh);
        if placed.simple_hulls {
            census.placed_with_hulls = census.placed_with_hulls.saturating_add(1);
        }
        for (b, mask) in placed.brushes {
            brushes.push(b);
            masks.push(mask);
            census.brushes = census.brushes.saturating_add(1);
            bump(&mut census.brushes_by_level, level.name.clone());
        }
        for e in placed.refused {
            bump(&mut census.brushes_refused, e);
        }
    }
    // Terrain (BL2_MMO fork, decision 2026-12-05-10): each cell's two triangles, each made a prism that reaches
    // TERRAIN_DEPTH below its top face (a convex brush; a flat triangle is not one). The prism is the host's stand-in
    // shape for a surface: the game's terrain collision is not read. UNVERIFIED.
    for (key, t) in scene.terrains.iter() {
        let Some(level) = scene.levels.get(key.level as usize) else {
            bump(&mut census.terrains_refused, "no such level".into());
            continue;
        };
        let field = match &t.field {
            Ok(f) => f,
            Err(e) => {
                bump(&mut census.terrains_refused, e.clone());
                continue;
            }
        };
        let pose = FramePlacement::new(t.pose.location, t.pose.rotation, t.pose.draw_scale, t.pose.draw_scale3d);
        let Some(affine) = pose.affine() else {
            bump(&mut census.terrains_refused, "a pose that does not place".into());
            continue;
        };
        census.terrains_read = census.terrains_read.saturating_add(1);
        let source = u32::MAX;
        for cell in field.cells() {
            census.terrain_cells = census.terrain_cells.saturating_add(1);
            for tri in field.triangles(cell) {
                let top: Vec<V3> = tri.iter().map(|p| affine.point(*p)).collect();
                let mut points = top.clone();
                points.extend(top.iter().map(|p| [p[0], p[1], p[2] - TERRAIN_DEPTH]));
                match Brush::from_hull(&points, &[], source) {
                    Ok(b) => {
                        brushes.push(b);
                        census.brushes = census.brushes.saturating_add(1);
                        bump(&mut census.brushes_by_level, level.name.clone());
                    }
                    Err(e) => bump(&mut census.brushes_refused, format!("terrain: {e}")),
                }
            }
        }
    }
    // BSP (BL2_MMO fork, decision 2026-12-05-12): each root model polygon's fan triangles, each made a prism that
    // reaches BSP_DEPTH behind its plane (into the solid side the plane's normal faces away from). A stand-in shape: the
    // game's BSP collision is not read. UNVERIFIED. Volume-owned models are not read.
    for (key, model) in scene.bsp.iter() {
        let model = match model {
            Ok(m) => m,
            Err(e) => {
                bump(&mut census.bsp_refused, e.clone());
                continue;
            }
        };
        let level = scene.levels.get(key.level as usize).map(|l| l.name.clone()).unwrap_or_default();
        census.bsp_models_read = census.bsp_models_read.saturating_add(1);
        for polygon in &model.polygons {
            let n = [polygon.plane[0], polygon.plane[1], polygon.plane[2]];
            for t in &polygon.triangles {
                census.bsp_triangles = census.bsp_triangles.saturating_add(1);
                let top: Vec<V3> = t.iter().map(|&i| polygon.points[i]).collect();
                let mut points = top.clone();
                points.extend(top.iter().map(|p| [p[0] - n[0] * BSP_DEPTH, p[1] - n[1] * BSP_DEPTH, p[2] - n[2] * BSP_DEPTH]));
                match Brush::from_hull(&points, &[], u32::MAX) {
                    Ok(b) => {
                        brushes.push(b);
                        census.brushes = census.brushes.saturating_add(1);
                        bump(&mut census.brushes_by_level, level.clone());
                    }
                    Err(e) => bump(&mut census.brushes_refused, format!("BSP: {e}")),
                }
            }
        }
    }
    // Blocking volumes (BL2_MMO fork, decision 2026-12-05-13; a port of `tools/collision_volumes.py`): each placed
    // volume of a blocking-family class whose flags `bCollideActors` and `bBlockActors` are both true (class defaults
    // through the definition store) has its brush component's `BrushAggGeom` hulls placed at its `Location`. A volume
    // that tags `Rotation`, `DrawScale`, `DrawScale3D` or `PrePivot` is refused (the brush transform's order is not
    // read); a `DynamicBlockingVolume` is left out (Kismet may switch it; its live state is not observed). UNVERIFIED.
    for (key, class) in scene.blocking_volumes.iter() {
        let Some(level) = scene.levels.get(key.level as usize) else { continue };
        if class.rsplit('.').next() == Some("DynamicBlockingVolume") {
            census.volumes_dynamic = census.volumes_dynamic.saturating_add(1);
            continue;
        }
        match volume_hulls(scene, defs, space, *key) {
            Ok(None) => census.volumes_not_blocking = census.volumes_not_blocking.saturating_add(1),
            Ok(Some((location, hulls))) => {
                census.volumes_blocking = census.volumes_blocking.saturating_add(1);
                for hull in &hulls {
                    census.volume_hulls = census.volume_hulls.saturating_add(1);
                    let points: Vec<V3> = hull
                        .vertices
                        .iter()
                        .map(|v| [v[0] + location[0], v[1] + location[1], v[2] + location[2]])
                        .collect();
                    match Brush::from_hull(&points, &hull.triangles, u32::MAX) {
                        Ok(b) => {
                            brushes.push(b);
                            census.brushes = census.brushes.saturating_add(1);
                            bump(&mut census.brushes_by_level, level.name.clone());
                        }
                        Err(e) => bump(&mut census.brushes_refused, format!("volume: {e}")),
                    }
                }
            }
            Err(e) => bump(&mut census.volumes_refused, e),
        }
    }
    let volume_models: u64 =
        scene.models.values().map(|m| u64::from(m.models)).sum::<u64>().saturating_sub(scene.bsp.len() as u64);
    census.not_yet.push((
        "BSP collision of volume-owned models".into(),
        volume_models,
        NotYet::not_read("a volume-owned BSP model (its non-zero prefix)", RECORD),
    ));
    census.not_yet.push((
        "dynamic blocking volumes (their live state)".into(),
        census.volumes_dynamic as u64,
        NotYet::needs_real_game("a DynamicBlockingVolume's state after Kismet", 1, RECORD),
    ));
    // Lane V6-MESHCOLL: the kDOP triangles are read now; what stays out is a refused kDOP and unreadable flags.
    let mesh_left_out = census.mesh.per_poly_refused.values().sum::<usize>()
        + census.mesh.flags_unreadable.values().sum::<usize>();
    census.not_yet.push((
        "mesh placements whose kDOP data or collision flags did not read".into(),
        mesh_left_out as u64,
        NotYet::not_read("a refused kDOP tree or unreadable collision flags", RECORD),
    ));
    LevelCollision { world: CollisionWorld::with_masks(brushes, &masks), census }
}

/// A blocking volume's placement and hulls (the block above): `Ok(None)` when its flags do not both block.
fn volume_hulls(
    scene: &Scene,
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    key: crate::scene::ExportKey,
) -> Result<Option<([f64; 3], Vec<crate::collision::ConvexHull>)>, String> {
    use ow_package::props::{self, NoArrayTypes, PropValue};
    let level = scene.levels.get(key.level as usize).ok_or("no such level")?;
    let tagged = {
        let pkg = defs.code_mut().1.get(level.package);
        props::read_tagged(pkg, key.export, 26, &NoArrayTypes).map_err(|e| e.to_string())?
    };
    for name in ["Rotation", "DrawScale", "DrawScale3D", "PrePivot"] {
        if tagged.entries.iter().any(|e| e.name == name) {
            return Err(format!("an unsupported volume transform field: {name}"));
        }
    }
    let location = match tagged.entries.iter().find(|e| e.name == "Location").map(|e| &e.value) {
        Some(PropValue::Struct { fields, .. }) => {
            let axis = |n: &str| match fields.iter().find(|f| f.name == n).map(|f| &f.value) {
                Some(PropValue::Float(v)) => Some(f64::from(*v)),
                _ => None,
            };
            match (axis("X"), axis("Y"), axis("Z")) {
                (Some(x), Some(y), Some(z)) => [x, y, z],
                _ => return Err("a Location that is not a vector".into()),
            }
        }
        _ => return Err("a volume without Location".into()),
    };
    let actor = defs
        .load_export(space, level.package, key.export, PropertyPrefix::PlacedActor)
        .map_err(|e| e.to_string())?;
    let blocks = read_bool(space, actor, "bCollideActors")? && read_bool(space, actor, "bBlockActors")?;
    if !blocks {
        return Ok(None);
    }
    let component = ["CollisionComponent", "BrushComponent"]
        .iter()
        .find_map(|n| match tagged.entries.iter().find(|e| e.name == *n).map(|e| &e.value) {
            Some(PropValue::Object(i)) if *i > 0 => Some(*i),
            _ => None,
        })
        .ok_or("a blocking volume without a brush component")?;
    let body = {
        let pkg = defs.code_mut().1.get(level.package);
        crate::collision::read_brush_aggregate(pkg, component).map_err(|e| e.to_string())?
    };
    if body.hulls.is_empty() {
        return Err("a volume aggregate with no convex hull".into());
    }
    Ok(Some((location, body.hulls)))
}

/// The mesh's body: resolved from its `body_setup` reference in the holder package, then read.
fn body_of(scene: &Scene, defs: &mut DefStore, mesh: &str) -> BodyState {
    let Some(m) = scene.meshes.get(mesh) else {
        return BodyState::NotDecoded;
    };
    let (MeshStatus::Decoded(asset), Some(holder)) = (&m.status, &m.holder) else {
        return BodyState::NotDecoded;
    };
    if asset.body_setup == 0 {
        return BodyState::NoBody;
    }
    let resolved = defs.code_mut().1.resolve(holder.package, asset.body_setup);
    match resolved {
        Ok(Some((package, index))) => match read_body_setup(defs.packages().get(package), index) {
            Ok(body) => BodyState::Decoded(body),
            Err(e) => BodyState::Refused(e.to_string()),
        },
        Ok(None) => BodyState::NoBody,
        Err(e) => BodyState::Refused(e.to_string()),
    }
}

/// True when the component's own tags set `CollideActors` or `BlockActors` false (`prepare_level.py` reads only
/// these). An unreadable stream counts as not set.
fn own_flag_false(defs: &DefStore, package: ow_package::PackageId, export: i32) -> bool {
    let pkg = defs.packages().get(package);
    let Ok(tagged) = ow_package::props::read_tagged(
        pkg,
        export,
        PropertyPrefix::Component.bytes(),
        &ow_package::props::NoArrayTypes,
    ) else {
        return false;
    };
    tagged.entries.iter().any(|e| {
        matches!(
            (e.name.as_str(), &e.value),
            ("CollideActors" | "BlockActors", ow_package::props::PropValue::Bool(false))
        )
    })
}

/// A placement's world transform.
fn world_affine(pose: &Pose) -> Option<Affine> {
    match pose {
        Pose::Attached { actor, component } => component_to_world(
            &FramePlacement::new(component.translation, component.rotation, component.scale, component.scale3d),
            &FramePlacement::new(actor.location, actor.rotation, actor.draw_scale, actor.draw_scale3d),
        ),
        Pose::Collection { matrix, scale3d, scale, .. } => {
            let plane = |i: usize| [matrix[i], matrix[i + 1], matrix[i + 2], matrix[i + 3]];
            let m = Ue3Matrix { x_plane: plane(0), y_plane: plane(4), z_plane: plane(8), w_plane: plane(12) };
            Affine::from_ue3_matrix(&m, [scale3d[0] * scale, scale3d[1] * scale, scale3d[2] * scale])
        }
    }
}

fn bump(map: &mut DetMap<String, usize>, key: String) {
    let n = map.entry(key).or_insert(0);
    *n = n.saturating_add(1);
}

fn read_bool(space: &ObjectSpace, o: ObjRef, name: &str) -> Result<bool, String> {
    let class = space.heap.get(o).map_err(|e| e.to_string())?.class;
    let Some(p) = space.prop(class, name) else {
        return Err(format!("the class declares no {name}"));
    };
    match space.read(o, PropAddr::scalar(p)).map_err(|e| format!("{name}: {e}"))? {
        Value::Bool(b) => Ok(*b),
        v => Err(format!("{name} is a {}, not a bool", v.kind_name())),
    }
}
