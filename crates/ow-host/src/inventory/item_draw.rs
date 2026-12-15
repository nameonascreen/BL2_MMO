//! BL2_MMO fork (AI-assisted, Claude Code). The dropped items that are not weapons (cash, ammo, health, mission items
//! such as Echo recorders) drawn in play with their own mesh. Decision `docs/decisions/2026-12/2026-12-11-05-*`.
//!
//! **What is drawn.** For each published pickup ([`super::pickups::published`]) whose item names a static mesh (the
//! item's `Mesh` component after `WillowItem.InitMeshes`, which sets it from the definition's
//! `NonCompositeStaticMesh`) and whose actor is not hidden, that mesh is drawn at the pickup's location and rotation
//! ([`item_placement`]); a tossed pickup lies where the host's fall stand-in put it, as the guns do (the game's fall
//! and rigid-body settle are native and not read: UNVERIFIED). A skeletal item mesh, and an item drawn as a
//! composite, are not drawn (counted).
//!
//! **How.** The first time a mesh path is seen, it is read through a package store of this module's own (opened on
//! the install at that moment, so the scene's store is not touched after the level load): the mesh as a placed
//! static mesh's is read (`Scene::add_spawned_static`), its sections' looks picked as a pawn's are
//! (`crate::anim::pawns::look::choose`, the static meshes' diffuse rule), and it is uploaded as a one-bone skinned
//! mesh, every vertex on the bone at weight 1, so it draws in the scene's world-object pass as the pawns and the
//! dropped guns do. Each pickup holding that mesh gets its own upload (a skinned mesh holds one placement at a time).
//! The lighting is the pawns' and the guns', not the static meshes' baked light (a dropped item has none anyway).
//! Translucent sections are not drawn (the pass is opaque; counted by `look::choose`).

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::OnceLock;

use ow_assets::skeletal::{Bone, BoneTransform, Influence, SkeletalMesh, SkinSection, SkinVertex};
use ow_core::{DetMap, ParityMode};
use ow_defs::DefStore;
use ow_defs::identity::IdentityPolicy;
use ow_object::heap::ObjectSpace;

use crate::anim::gpu::{SectionLook, SkinnedMesh};
use crate::anim::pawns::look::{self, TextureCache};
use crate::frame::Mat4;
use crate::material::MaterialLibrary;
use crate::scene::Scene;

static COOKED: OnceLock<PathBuf> = OnceLock::new();

/// The install's cooked folder, which the drawer opens its own store on (set once at the level load).
pub fn set_cooked(cooked: PathBuf) {
    let _ = COOKED.set(cooked);
}

/// One mesh read for drawing: its CPU copy (to upload more instances), its looks, and its uploads.
struct ItemMesh {
    mesh: SkeletalMesh,
    normals: Vec<[f32; 3]>,
    sections: Vec<look::SectionChoice>,
    views: Vec<Option<wgpu::TextureView>>,
    /// The decoded textures, until the first upload ([`ItemMesh::upload_textures`]).
    decoded: Vec<ow_assets::texture::TextureAsset>,
    instances: Vec<SkinnedMesh>,
}

#[derive(Default)]
struct Drawer {
    store: Option<Result<(DefStore, ObjectSpace, Scene), String>>,
    meshes: DetMap<String, Result<ItemMesh, String>>,
    next_key: i32,
    /// How many pickups each frame drew and did not draw, by reason (logged when it changes).
    last_report: String,
}

thread_local! {
    static DRAWER: RefCell<Drawer> = RefCell::new(Drawer::default());
}

pub(crate) fn open_store() -> Result<(DefStore, ObjectSpace, Scene), String> {
    let cooked = COOKED.get().ok_or("the install's cooked folder was not given")?.clone();
    // BL2_MMO fork (decision 2026-12-15-13): with the DLC folders (DLC items and a DLC class's body).
    let defs = DefStore::new(ow_assets::movement::sanctuary::installed_store(&cooked)?, IdentityPolicy::FirstInScanOrder, ParityMode::Off);
    let scene = Scene::empty("ItemPickups", crate::scene::SceneAssets::new(cooked));
    Ok((defs, ObjectSpace::new(), scene))
}

/// Reads mesh `path` and picks its sections' looks (module documentation).
fn read_mesh(store: &mut (DefStore, ObjectSpace, Scene), key: i32, path: &str) -> Result<ItemMesh, String> {
    use ow_assets::scene::{ActorPose, ComponentPose, ExportKey, MeshStatus, Pose, SPAWNED_LEVEL};
    let (defs, space, scene) = store;
    let pose = Pose::Attached {
        actor: ActorPose { location: [0.0; 3], rotation: ow_core::units::Rotator::new(0, 0, 0), draw_scale: 1.0, draw_scale3d: [1.0; 3] },
        component: ComponentPose { translation: [0.0; 3], rotation: ow_core::units::Rotator::new(0, 0, 0), scale: 1.0, scale3d: [1.0; 3] },
    };
    let key = ExportKey { level: SPAWNED_LEVEL, export: key };
    let mesh_path = scene
        .add_spawned_static(defs, space, key, path, "WillowGame.WillowPickup", path, pose, &[])
        .map_err(|e| e.to_string())?;
    scene.placements.shift_remove(&key);
    let read = scene.meshes.get(mesh_path.as_str()).ok_or("the scene kept no mesh")?;
    let MeshStatus::Decoded(asset) = &read.status else { return Err("the mesh did not decode".into()) };
    let lod = asset.lods.first().ok_or("the mesh has no LOD")?;
    if lod.vertices.is_empty() || lod.indices.is_empty() {
        return Err("the mesh's first LOD is empty".into());
    }
    let materials = read.section_materials.clone();
    let vertices: Vec<SkinVertex> = lod
        .vertices
        .iter()
        .enumerate()
        .map(|(i, v)| {
            SkinVertex::new(v.position, v.uvs.first().copied().unwrap_or([0.0; 2]), i, vec![Influence::new(0, 1.0)])
        })
        .collect();
    let normals: Vec<[f32; 3]> = lod.vertices.iter().map(|v| v.normal).collect();
    let sections: Vec<SkinSection> = lod
        .sections
        .iter()
        .enumerate()
        .map(|(k, s)| SkinSection::new(k, s.first_index as usize, s.face_count as usize))
        .collect();
    let names: Vec<String> = materials.iter().map(|m| m.clone().unwrap_or_default()).collect();
    let mesh = SkeletalMesh::new(vec![Bone::new("Root", None, BoneTransform::IDENTITY)], vertices, lod.indices.clone(), sections, names);
    let list: Vec<(Option<String>, u32, u32)> = lod
        .sections
        .iter()
        .enumerate()
        .map(|(k, s)| (materials.get(k).cloned().flatten(), s.first_index, s.face_count.saturating_mul(3)))
        .collect();
    let library = MaterialLibrary::read(defs, space, scene);
    let mut cache = TextureCache::default();
    let defs: &DefStore = defs;
    let scene: &Scene = scene;
    let choices = look::choose(&list, scene, &library, [0.6; 3], &mut cache, &mut |p| crate::material::decode_texture(defs, scene, &library, p));
    let decoded = std::mem::take(&mut cache.decoded);
    Ok(ItemMesh { mesh, normals, sections: choices, views: Vec::new(), decoded, instances: Vec::new() })
}

impl ItemMesh {
    fn upload_textures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.decoded.is_empty() {
            return;
        }
        let decoded = std::mem::take(&mut self.decoded);
        let max = device.limits().max_texture_dimension_2d;
        self.views = decoded
            .iter()
            .map(|t| {
                let chain = crate::render::mip_chain(t, max);
                if chain.is_empty() {
                    return None;
                }
                let levels: Vec<(u32, u32, &[u8])> = chain.iter().map(|&i| (t.mips[i].width, t.mips[i].height, t.mips[i].rgba.as_slice())).collect();
                let srgb = crate::colour::space_of(t).is_srgb();
                Some(crate::render::upload_rgba(device, queue, &levels, srgb).create_view(&Default::default()))
            })
            .collect();
    }

    /// One more upload of the mesh for drawing into `format` targets.
    fn new_instance(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<SkinnedMesh, String> {
        let mut gpu = SkinnedMesh::new(device, format, &self.mesh, &self.normals)?;
        let grey = [0.6; 3];
        if self.sections.is_empty() {
            gpu.set_color(grey);
            return Ok(gpu);
        }
        gpu.set_color([1.0; 3]);
        let looks: Vec<SectionLook<'_>> = self
            .sections
            .iter()
            .filter(|c| c.outcome != look::Outcome::Blended && c.index_count > 0)
            .map(|c| SectionLook {
                first_index: c.first_index,
                index_count: c.index_count,
                texture: c.texture.and_then(|i| self.views.get(i)).and_then(Option::as_ref),
                tint: match c.texture {
                    Some(i) if !self.views.get(i).is_some_and(Option::is_some) => grey,
                    _ => c.tint,
                },
                clip: c.clip,
                specular: c.specular,
                specular_texture: c.specular_texture.and_then(|i| self.views.get(i)).and_then(Option::as_ref),
                unlit: c.unlit, // decision 2026-12-13-03
                character: None,
            })
            .collect();
        gpu.set_sections(device, &looks)?;
        Ok(gpu)
    }
}

/// Where an item's mesh is drawn: at the pickup actor's own `Location` and `Rotation`, its origin there, as the
/// game attaches the item's mesh to the pickup (`AttachMeshToPickup`). A tossed pickup's location is where the host's
/// fall stand-in landed it ([`super::pickups`]); a placed one's is where the level put it.
pub fn item_placement(location: [f32; 3], rotation: [i32; 3]) -> Option<Mat4> {
    use crate::frame::{Placement, ToEngine};
    let r = ow_core::units::Rotator::new(rotation[0], rotation[1], rotation[2]);
    Some(Placement::new(location, r, 1.0, [1.0; 3]).affine()?.to_engine())
}

/// The item meshes ready to draw this frame: each prepared (skinned at its place, given the view) and to be drawn with
/// [`draw_in`] inside the scene's world-object pass. Reads and uploads what it has not yet (module documentation).
pub fn prepare(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    encoder: &mut wgpu::CommandEncoder,
    format: wgpu::TextureFormat,
    vp: &Mat4,
    lighting: &crate::render::Lighting,
) {
    let (_, pickups) = super::pickups::published();
    DRAWER.with(|d| {
        let mut d = d.borrow_mut();
        let d = &mut *d;
        let mut used: DetMap<String, usize> = DetMap::new();
        let mut counts: DetMap<String, usize> = DetMap::new();
        for p in &pickups {
            if p.key.is_some() {
                continue;
            }
            let Some((path, is_static)) = &p.mesh else {
                *counts.entry("no item mesh".into()).or_default() += 1;
                continue;
            };
            if !is_static {
                *counts.entry("a skeletal item mesh (not drawn)".into()).or_default() += 1;
                continue;
            }
            if p.hidden {
                *counts.entry("hidden".into()).or_default() += 1;
                continue;
            }
            if !d.meshes.contains_key(path) {
                let store = d.store.get_or_insert_with(open_store);
                let read = match store {
                    Ok(store) => {
                        d.next_key += 1;
                        read_mesh(store, d.next_key, path)
                    }
                    Err(e) => Err(format!("the drawer's store did not open: {e}")),
                };
                match &read {
                    Ok(m) => println!(
                        "item pickups (BL2_MMO fork): {path} read for drawing: {} triangles, {} sections ({})",
                        m.mesh.indices.len() / 3,
                        m.sections.len(),
                        m.sections.iter().map(|s| s.outcome.label()).collect::<Vec<_>>().join(", ")
                    ),
                    Err(e) => println!("item pickups (BL2_MMO fork): {path} not drawn: {e}"),
                }
                d.meshes.insert(path.clone(), read);
            }
            let Some(Ok(m)) = d.meshes.get_mut(path) else {
                *counts.entry("its mesh did not read".into()).or_default() += 1;
                continue;
            };
            m.upload_textures(device, queue);
            let n = used.entry(path.clone()).or_default();
            if m.instances.len() <= *n {
                match m.new_instance(device, format) {
                    Ok(g) => m.instances.push(g),
                    Err(e) => {
                        *counts.entry(format!("upload refused: {e}")).or_default() += 1;
                        continue;
                    }
                }
            }
            let Some(place) = item_placement(p.location, p.rotation) else {
                *counts.entry("no finite placement".into()).or_default() += 1;
                continue;
            };
            let g = &m.instances[*n];
            if let Err(e) = g.skin(queue, encoder, &[Mat4::IDENTITY], &place) {
                *counts.entry(format!("skin refused: {e}")).or_default() += 1;
                continue;
            }
            g.set_view(queue, vp, lighting);
            *n += 1;
            *counts.entry("drawn".into()).or_default() += 1;
        }
        let report = counts.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", ");
        if report != d.last_report {
            if !report.is_empty() {
                println!("item pickups (BL2_MMO fork): {report}");
            }
            d.last_report = report;
        }
        FRAME.with(|f| *f.borrow_mut() = used);
    });
}

/// BL2_MMO fork (decision 2026-12-11-19): a list cell's thumbnail of the item whose static mesh is `path`, drawn alone
/// at the origin as [`prepare`] places a pickup's (the same store and mesh cache), framed by its bounds with the
/// inventory thumbnails' camera (`super::thumbs::camera`). `Ok(None)` when it has nothing to draw.
pub fn thumbnail(
    path: &str,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
) -> Result<Option<super::thumbs::Thumb>, String> {
    DRAWER.with(|d| {
        let mut d = d.borrow_mut();
        let d = &mut *d;
        if !d.meshes.contains_key(path) {
            let store = d.store.get_or_insert_with(open_store);
            let read = match store {
                Ok(store) => {
                    d.next_key += 1;
                    read_mesh(store, d.next_key, path)
                }
                Err(e) => Err(format!("the drawer's store did not open: {e}")),
            };
            d.meshes.insert(path.to_string(), read);
        }
        let m = match d.meshes.get_mut(path) {
            Some(Ok(m)) => m,
            Some(Err(e)) => return Err(e.clone()),
            None => return Ok(None),
        };
        m.upload_textures(device, queue);
        let place = item_placement([0.0; 3], [0, 0, 0]).ok_or("no finite placement")?;
        // The bounds of the placed vertices (the frame the camera works in).
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &m.mesh.vertices {
            let p = place.apply([v.position[0], v.position[1], v.position[2], 1.0]);
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        if m.mesh.vertices.is_empty() {
            return Ok(None);
        }
        let g = m.new_instance(device, format)?;
        super::thumbs::render_with(device, queue, format, lo, hi, &mut |queue, encoder, cv, dv, vp| {
            g.skin(queue, encoder, &[Mat4::IDENTITY], &place)?;
            g.set_view(queue, vp, &crate::render::Lighting::viewer());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("inventory thumbnail item"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: cv,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: dv,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            g.draw_in(&mut pass);
            Ok(true)
        })
    })
}

thread_local! {
    /// How many instances of each mesh [`prepare`] placed this frame.
    static FRAME: RefCell<DetMap<String, usize>> = RefCell::new(DetMap::new());
}

/// Draws what [`prepare`] placed this frame into `pass`.
pub fn draw_in(pass: &mut wgpu::RenderPass<'_>) {
    DRAWER.with(|d| {
        let d = d.borrow();
        FRAME.with(|f| {
            for (path, n) in f.borrow().iter() {
                if let Some(Ok(m)) = d.meshes.get(path) {
                    for g in m.instances.iter().take(*n) {
                        g.draw_in(pass);
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An invented pickup at rest with no rotation: the mesh's origin goes to the pickup's location.
    #[test]
    fn an_unturned_item_sits_at_its_pickup() {
        let m = item_placement([10.0, -20.0, 30.0], [0; 3]).unwrap();
        let o = m.cols[3];
        assert!((o[0] - 10.0).abs() < 1e-3 && (o[1] + 20.0).abs() < 1e-3 && (o[2] - 30.0).abs() < 1e-3, "{o:?}");
    }
}
