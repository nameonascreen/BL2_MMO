//! Owner: lane V2-PAWNS (BL2_MMO fork, visual parity plan). A pawn's skeletal mesh read from the player's own
//! packages, not from a UModel export: `ow_assets::skeletal_lods::read_lod0_geometry` (lane SKELMESH-LOD-LAYER's
//! fitted reader, its every check made, UNVERIFIED as the game's layout) gives LOD 0's sections, indices and
//! vertices and the reference skeleton; this module turns them into the [`SkeletalMesh`] the pose, skin and GPU code
//! already take, and resolves the mesh's materials through the store.
//!
//! AI-assisted (Claude Code). Written from the reader's own documentation; no listing was used.
//!
//! **Bones.** Each reference bone's rotation and position become its bind transform as they are: the installed
//! census of decision 2026-11-25-27 found them equal, bone for bone, to the `.psk` reader's for UModel's export of the
//! same mesh (106 meshes). **Vertices.** Position and UV set 0 as read; the influences are the vertex's weighted bones
//! (already mapped through its chunk's bone map), each weight its byte over 255. The stored weights sum to 255, so the
//! weights sum to 1 within float rounding; nothing is renormalised. The fitted meanings of these fields are the
//! reader's and stay UNVERIFIED. **Welding.** Vertices with bit-identical positions share a point, so
//! [`super::super::gpu::bind_normals`] smooths across UV seams as it does for a `.psk`'s welded points (a host choice:
//! the packed tangent basis of the vertex buffer is not used, its meaning being fitted only).
//!
//! **Materials.** The mesh's own material references (the reader's item 2), each overridden by the pawn component's
//! `Materials` entry of the same index where that entry is set (UE3's `MeshComponent` rule, public; UNVERIFIED for
//! BL2).

use ow_assets::skeletal::{Bone, BoneTransform, Influence, SkeletalMesh, SkinSection, SkinVertex};
use ow_assets::skeletal_lods::{LodGeometry, RefBone, read_lod0_geometry};
use ow_core::DetMap;
use ow_defs::DefStore;
use ow_object::heap::{ObjectSpace, Origin};
use ow_object::ids::ObjRef;

/// Where an export's tagged properties start in its payload (after the 4-byte net index), as the asset commands pass
/// it to the readers (`ow-cli` `skeletal_source::EXPORT_PROPERTY_OFFSET`).
pub const EXPORT_PROPERTY_OFFSET: usize = 4;

/// A mesh read from its package: the mesh, and each material slot's store handle (`None` for an empty slot or a
/// reference the store does not resolve; the reason is in `unresolved`).
pub struct PackageMesh {
    pub mesh: SkeletalMesh,
    pub materials: Vec<Option<ObjRef>>,
    pub unresolved: Vec<String>,
    /// Lane V1-CHARMAT hook: each vertex's packed bytes 0-7 (the fitted tangent basis), in the mesh's vertex order.
    pub packed: Vec<[u8; 8]>,
}

/// Builds the host's mesh from a read's skeleton and LOD 0 geometry (module documentation). Material names are left
/// empty; the caller fills them.
pub fn mesh_from_lod(skeleton: &[RefBone], geometry: &LodGeometry, materials: usize) -> Result<SkeletalMesh, String> {
    let bones: Vec<Bone> = skeleton
        .iter()
        .map(|b| Bone::new(b.name.clone(), b.parent, BoneTransform::new(b.rotation, b.position)))
        .collect();
    let mut points: DetMap<[u32; 3], usize> = DetMap::new();
    let mut vertices = Vec::with_capacity(geometry.vertices.len());
    for v in &geometry.vertices {
        let key = v.position.map(f32::to_bits);
        let next = points.len();
        let point = *points.entry(key).or_insert(next);
        let influences: Vec<Influence> = (0..4)
            .filter(|&k| v.weights[k] > 0)
            .map(|k| Influence::new(usize::from(v.bones[k]), f32::from(v.weights[k]) / 255.0))
            .collect();
        if influences.is_empty() || influences.iter().any(|i| i.bone >= bones.len()) {
            return Err("a vertex has no influence or names a bone past the skeleton".into());
        }
        vertices.push(SkinVertex::new(v.position, v.uv, point, influences));
    }
    let sections: Vec<SkinSection> = geometry
        .sections
        .iter()
        .map(|s| SkinSection::new(usize::from(s.material), s.first_index, s.triangles))
        .collect();
    let mut mesh = SkeletalMesh::new(bones, vertices, geometry.indices.clone(), sections, vec![String::new(); materials]);
    mesh.point_count = points.len();
    // Lane V1-WEAPMAT hook: UV set 1, kept only when it covers every vertex.
    if geometry.uv1.len() == mesh.vertices.len() {
        mesh.uv1 = geometry.uv1.clone();
    }
    Ok(mesh)
}

/// Reads mesh handle `mesh` (a `SkeletalMesh` export the store has located) from its package, with its materials
/// resolved through the store and overridden by `overrides` (module documentation).
pub fn read_package_mesh(
    defs: &mut DefStore,
    space: &mut ObjectSpace,
    mesh: ObjRef,
    overrides: &[Option<ObjRef>],
) -> Result<PackageMesh, String> {
    let (package, index) = match space.heap.get(mesh).map_err(|e| e.to_string())?.origin {
        Origin::Export { package, index } | Origin::Resource { package, index } if index > 0 => (package, index),
        other => return Err(format!("the mesh is not a package export ({other:?})")),
    };
    let typer = ow_package::schema::SchemaTyper::new_empty();
    let (read, geometry) = read_lod0_geometry(defs.packages().get(package), index, EXPORT_PROPERTY_OFFSET, &typer)
        .map_err(|e| format!("the skin reader refused the mesh: {e}"))?;
    let refs = read.prefix.material_refs.clone();
    let built = mesh_from_lod(&read.skeleton, &geometry, refs.len())?;
    let mut materials = Vec::with_capacity(refs.len().max(overrides.len()));
    let mut unresolved = Vec::new();
    for (slot, &r) in refs.iter().enumerate() {
        let own = if r == 0 {
            None
        } else {
            match defs.handle_of_ref(space, package, r) {
                Ok(o) => Some(o),
                Err(e) => {
                    unresolved.push(format!("material {slot}: {e}"));
                    None
                }
            }
        };
        materials.push(overrides.get(slot).copied().flatten().or(own));
    }
    let packed = geometry.vertices.iter().map(|v| v.packed).collect(); // Lane V1-CHARMAT hook
    Ok(PackageMesh { mesh: built, materials, unresolved, packed })
}
