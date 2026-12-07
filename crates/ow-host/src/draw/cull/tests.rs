//! Owner: lane V2-CULL. Tests on invented values (AGENTS.md rule 9): every path, distance, size and matrix is made up.

use super::*;
use crate::draw::DrawPlan;
use crate::lightmap::SceneLighting;
use crate::scene::{
    ActorPose, ComponentPose, HiddenFlags, MaterialStatus, Pose, SceneAssets, SceneMaterial, SceneMesh,
};
use ow_assets::mesh::{MeshAsset, MeshLod, MeshSection, MeshVertex};
use ow_core::units::Rotator;

fn key(export: i32) -> ExportKey {
    ExportKey { level: 0, export }
}

#[test]
fn the_baked_distance_wins_else_the_smallest_positive_source() {
    let own = ComponentDistances { cached: Some(800.0), max: Some(1200.0), ..ComponentDistances::default() };
    assert_eq!(effective_distance(&own, None, None), Some((800.0, DistanceSource::Cached)));
    assert_eq!(effective_distance(&own, Some(500.0), Some(300.0)), Some((800.0, DistanceSource::Cached)));
    let unbaked = ComponentDistances { max: Some(1200.0), ..ComponentDistances::default() };
    assert_eq!(effective_distance(&unbaked, Some(500.0), None), Some((500.0, DistanceSource::Volume)));
    assert_eq!(effective_distance(&unbaked, Some(0.0), Some(300.0)), Some((300.0, DistanceSource::Foliage)));
    // A tie goes to the first source.
    assert_eq!(effective_distance(&unbaked, Some(1200.0), None), Some((1200.0, DistanceSource::Max)));
    assert_eq!(effective_distance(&ComponentDistances::default(), None, None), None);
}

#[test]
fn component_tags_keep_positive_distances_and_a_forced_lod() {
    let entry = |name: &str, value: PropValue| PropEntry::new(name, 0, value, None);
    let tags = vec![
        entry("CachedMaxDrawDistance", PropValue::Float(640.0)),
        entry("MaxDrawDistance", PropValue::Float(0.0)),
        entry("MinDrawDistance", PropValue::Float(32.0)),
        entry("ForcedLodModel", PropValue::Int(2)),
        entry("bAllowCullDistanceVolume", PropValue::Bool(false)),
    ];
    let d = ComponentDistances::of(&tags);
    assert_eq!((d.cached, d.max, d.ld, d.min, d.forced_lod), (Some(640.0), None, None, Some(32.0), Some(2)));
    assert!(d.volume_refused);
    assert!(!ComponentDistances::of(&tags[..1]).volume_refused);
}

/// A volume that is the box from -100 to 100 on every axis.
fn volume(pairs: Vec<(f32, f32)>) -> CullVolume {
    let corners: Vec<[f64; 3]> =
        (0..8).map(|i| [if i & 1 == 0 { -100.0 } else { 100.0 }, if i & 2 == 0 { -100.0 } else { 100.0 }, if i & 4 == 0 { -100.0 } else { 100.0 }]).collect();
    CullVolume { path: "Test_P.V".into(), enabled: true, pairs, hulls: vec![hull_planes(&corners, &[])], unread: None }
}

#[test]
fn a_volume_gives_the_distance_of_the_closest_size_to_what_it_encompasses() {
    let v = volume(vec![(64.0, 1000.0), (256.0, 3000.0), (1024.0, 0.0)]);
    assert_eq!(v.distance_for(100.0), Some(1000.0));
    assert_eq!(v.distance_for(200.0), Some(3000.0));
    // The closest pair says 0: not culled by this volume.
    assert_eq!(v.distance_for(900.0), None);
    let volumes = vec![v.clone(), volume(vec![(100.0, 700.0)])];
    assert_eq!(volume_distance(&volumes, [0.0; 3], 100.0), Some(700.0));
    assert_eq!(volume_distance(&volumes, [500.0, 0.0, 0.0], 100.0), None);
    let mut off = v;
    off.enabled = false;
    assert_eq!(volume_distance(&[off], [0.0; 3], 100.0), None);
}

#[test]
fn lods_switch_below_each_threshold_scaled_by_the_ratio() {
    let t = lod_thresholds(3, None);
    assert_eq!(t, vec![LOD_SCREEN_SIZES[0], LOD_SCREEN_SIZES[1]]);
    assert_eq!((lod_for(1.0, &t), lod_for(0.2, &t), lod_for(0.01, &t)), (0, 1, 2));
    // A ratio of 2 halves the thresholds (detail kept longer); a fifth LOD halves the last size.
    assert_eq!(lod_thresholds(2, Some(2.0)), vec![LOD_SCREEN_SIZES[0] / 2.0]);
    let five = lod_thresholds(5, None);
    assert_eq!(five[3], LOD_SCREEN_SIZES[2] * 0.5);
    assert!(lod_thresholds(1, None).is_empty());
}

#[test]
fn the_projection_scale_is_row_one_over_row_three() {
    // Rows: y scaled by 3, w = the view direction scaled by 2 (the unit scale cancels).
    let mut m = Mat4 { cols: [[0.0; 4]; 4] };
    m.cols[0][0] = 1.5;
    m.cols[2][1] = 6.0;
    m.cols[1][3] = 2.0;
    assert_eq!(projection_scale(&m), Some(3.0));
    assert_eq!(projection_scale(&Mat4 { cols: [[0.0; 4]; 4] }), None);
}

fn group(slots: Vec<Vec<(BatchKey, u32)>>, distance: Option<f32>, thresholds: Vec<f32>) -> CullGroup {
    CullGroup { slots, center: [0.0; 3], radius: 50.0, distance, thresholds, forced: None, world: Mat4::IDENTITY, foliage: true }
}

fn batch(mesh: u32) -> BatchKey {
    BatchKey { mesh, section: 0, material: None, lighting: None, two_sided: true, mirrored: false }
}

/// A view-projection with a vertical scale of 1 (rows y and w unit).
fn view_proj() -> Mat4 {
    let mut m = Mat4::IDENTITY;
    m.cols[2][3] = 1.0;
    m.cols[3][3] = 0.0;
    m
}

#[test]
fn culling_hides_past_the_distance_and_restores_within_it_writing_only_changes() {
    // Moved from lane V2-FOLIAGE's tests with its cull list: one group per entry, LOD 0 only.
    let mut far = group(vec![vec![(batch(0), 0)]], Some(100.0), Vec::new());
    far.center = [1000.0, 0.0, 0.0];
    let plan = PlanCull { groups: vec![group(vec![vec![(batch(0), 1)]], Some(100.0), Vec::new()), far], ..Default::default() };
    let mut gpu = CullGpu::new(&plan, &|_, i| Some(176 * u64::from(i + 1)));
    assert_eq!((gpu.len(), gpu.not_uploaded, gpu.foliage_instances()), (2, 0, 2));
    let mut writes: Vec<(u64, bool)> = Vec::new();
    let mut record = |o: u64, b: &[u8]| writes.push((o, b.iter().all(|x| *x == 0)));
    let vp = view_proj();
    // At the origin: the far one goes, the near one stays (no write for it).
    gpu.update([0.0; 3], &vp, &mut record);
    assert_eq!((gpu.culled, gpu.foliage_culled), (1, 1));
    // Nothing changes, nothing is written; then the far one comes back and the near one goes.
    gpu.update([0.0; 3], &vp, &mut record);
    gpu.update([950.0, 0.0, 0.0], &vp, &mut record);
    assert_eq!(gpu.culled, 1);
    assert_eq!(writes, vec![(176, true), (352, true), (176, false)]);
    let none = CullGpu::new(&plan, &|_, _| None);
    assert_eq!(none.not_uploaded, 2);
}

#[test]
fn a_group_shows_one_lod_by_screen_size_and_keeps_a_rewritten_world() {
    // LOD 0 at offset 0, LOD 1 at 1000 and 1100 (two sections); LOD 1 below a screen size of 0.25.
    let plan = PlanCull {
        groups: vec![group(vec![vec![(batch(0), 0)], vec![(batch(1), 0), (batch(1), 1)]], None, vec![0.25])],
        ..Default::default()
    };
    let offsets = |k: &BatchKey, i: u32| Some(if k.mesh == 0 { 0 } else { 1000 + 100 * u64::from(i) });
    let mut gpu = CullGpu::new(&plan, &offsets);
    let mut writes: Vec<(u64, bool)> = Vec::new();
    let vp = view_proj();
    // At 100 uu the size is 50 / 100 = 0.5: LOD 0, as uploaded: no write.
    gpu.update([100.0, 0.0, 0.0], &vp, &mut |o, b| writes.push((o, b.iter().all(|x| *x == 0))));
    assert_eq!(gpu.lod_picks, vec![1]);
    // At 400 uu, 0.125: LOD 1 shown, LOD 0 zeroed.
    gpu.update([400.0, 0.0, 0.0], &vp, &mut |o, b| writes.push((o, b.iter().all(|x| *x == 0))));
    assert_eq!(gpu.lod_picks, vec![0, 1]);
    assert_eq!(writes, vec![(0, true), (1000, false), (1100, false)]);
    // A level hiding it rewrites LOD 0 with zeros: nothing is written there now (LOD 1 shows), and the next update
    // rewrites every slot with the new world.
    assert_eq!(gpu.rewritten(0, [0; 64]), [0; 64]);
    assert_eq!(gpu.rewritten(55, [7; 64]), [7; 64]);
    writes.clear();
    gpu.update([400.0, 0.0, 0.0], &vp, &mut |o, b| writes.push((o, b.iter().all(|x| *x == 0))));
    assert_eq!(writes, vec![(0, true), (1000, true), (1100, true)]);
    // A forced LOD wins over the size.
    let mut forced = plan.clone();
    forced.groups[0].forced = Some(1);
    let mut gpu = CullGpu::new(&forced, &offsets);
    gpu.update([1.0, 0.0, 0.0], &vp, &mut |_, _| {});
    assert_eq!(gpu.lod_picks, vec![0, 1]);
}

fn vertex(p: [f32; 3]) -> MeshVertex {
    let mut v = MeshVertex::default();
    v.position = p;
    v.normal = [0.0, 0.0, 1.0];
    v.uvs = vec![[0.0, 0.0]];
    v
}

/// LOD 0: a quad of two triangles; LOD 1: one triangle; both one section of material reference 5.
fn two_lod_mesh() -> SceneMesh {
    let mut asset = MeshAsset::default();
    for (points, indices) in [
        (vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [100.0, 100.0, 0.0], [0.0, 100.0, 0.0]], vec![0, 1, 2, 0, 2, 3]),
        (vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.0, 100.0, 0.0]], vec![0, 1, 2]),
    ] {
        let mut lod = MeshLod::default();
        let n = points.len() as u32;
        lod.vertices = points.into_iter().map(vertex).collect();
        lod.indices = indices;
        let mut s = MeshSection::default();
        s.material = 5;
        s.face_count = lod.indices.len() as u32 / 3;
        s.max_vertex = n - 1;
        lod.sections.push(s);
        asset.lods.push(lod);
    }
    SceneMesh { holder: None, status: MeshStatus::Decoded(asset), section_materials: vec![Some("Mats.Rock".into())] }
}

fn two_lod_scene() -> Scene {
    let mut scene = Scene::empty("Test_P", SceneAssets::new("."));
    scene.meshes.insert("Meshes.Rock".into(), two_lod_mesh());
    scene.materials.insert(
        "Mats.Rock".into(),
        SceneMaterial { class: "Engine.Material".into(), parent: None, textures: Vec::new(), two_sided: Some(false), status: MaterialStatus::Read },
    );
    let pose = Pose::Attached {
        actor: ActorPose { location: [500.0, 0.0, 0.0], rotation: Rotator::default(), draw_scale: 1.0, draw_scale3d: [1.0; 3] },
        component: ComponentPose { translation: [0.0; 3], rotation: Rotator::default(), scale: 1.0, scale3d: [1.0; 3] },
    };
    scene.placements.insert(
        key(1),
        Placement {
            path: "TheWorld.PersistentLevel.Rock".into(),
            owner_class: "Engine.StaticMeshActor".into(),
            mesh: "Meshes.Rock".into(),
            pose,
            hidden: HiddenFlags { hidden_game: false, owner_hidden: false },
            materials: Vec::new(),
        },
    );
    scene
}

#[test]
fn an_unlit_placement_gets_its_lod_one_instance_hidden_and_a_group() {
    let plan = DrawPlan::build(&two_lod_scene());
    assert_eq!(plan.meshes.len(), 2);
    assert_eq!((plan.meshes[1].lod, plan.meshes[1].vertices.len()), (1, 3));
    let s = &plan.cull.stats;
    assert_eq!((s.placements, s.multi_lod, s.lod_usable.clone(), s.lod_meshes, s.lod_instances, s.groups), (1, 1, vec![1], 1, 1, 1));
    let g = &plan.cull.groups[0];
    assert_eq!(g.slots.len(), 2);
    assert_eq!((g.distance, g.thresholds.clone()), (None, vec![LOD_SCREEN_SIZES[0]]));
    // Centre of the quad's box, radius to its corners.
    assert_eq!(g.center, [550.0, 50.0, 0.0]);
    assert!((g.radius - 50.0 * 2f32.sqrt()).abs() < 1e-3);
    // LOD 1's instance is uploaded with a zero world, in a batch of mesh 1 with LOD 0's material and sidedness.
    let (k1, i1) = g.slots[1][0];
    let lod1 = plan.batches.iter().find(|b| b.key == k1).unwrap();
    assert_eq!(lod1.instances[i1 as usize].world.cols, [[0.0; 4]; 4]);
    let (k0, _) = g.slots[0][0];
    assert_eq!((k1.mesh, k1.material, k1.two_sided), (1, k0.material, k0.two_sided));
    // The draw counts are LOD 0's alone.
    assert_eq!(plan.stats.instances, 1);
}

#[test]
fn a_lit_placement_keeps_lod_zero_where_the_lod_has_no_light_map() {
    use crate::lightmap::{ComponentLight, LightMap};
    let scene = two_lod_scene();
    let vertex = |n| ComponentLight {
        light_map: Some(LightMap::Vertex { samples: vec![[9; 8]; n], scales: [[1.0; 3]; 3] }),
        shadow: None,
        override_colours: None,
        lods: Vec::new(),
    };
    let mut l = SceneLighting::default();
    l.uv_sets.insert("Meshes.Rock".into(), 0);
    l.components.insert(key(1), vertex(4));
    let plan = DrawPlan::build_lit(&scene, None, Some(&l));
    assert_eq!(plan.cull.stats.kept.get(KeptWhy::LightMap.text()), Some(&1));
    assert_eq!(plan.cull.stats.groups, 0);
    // With LOD 1's own samples of its vertex count, LOD 1 is usable and lit by them in its own lighting slot.
    let mut lit = vertex(4);
    lit.lods.push(vertex(3));
    l.components.insert(key(1), lit);
    let plan = DrawPlan::build_lit(&scene, None, Some(&l));
    assert_eq!((plan.cull.stats.lod_usable.clone(), plan.cull.stats.lod_lit_vertex), (vec![1], 1));
    let (k1, _) = plan.cull.groups[0].slots[1][0];
    let samples = plan.lightings[k1.lighting.unwrap() as usize].samples.as_ref().unwrap();
    assert_eq!(samples.len(), 3);
}

#[test]
fn a_component_distance_registers_a_group_and_counts_its_source() {
    let mut scene = two_lod_scene();
    // One LOD only: the group exists for the distance alone.
    if let Some(m) = scene.meshes.get_mut("Meshes.Rock")
        && let MeshStatus::Decoded(a) = &mut m.status
    {
        a.lods.truncate(1);
    }
    let mut library = crate::material::MaterialLibrary::default();
    library.cull.components.insert(key(1), ComponentDistances { max: Some(900.0), ..ComponentDistances::default() });
    let plan = DrawPlan::build_with(&scene, Some(&library));
    let s = &plan.cull.stats;
    assert_eq!((s.with_distance, s.by_source[1], s.groups), (1, 1, 1));
    assert_eq!(plan.cull.groups[0].distance, Some(900.0));
    assert_eq!(plan.cull.groups[0].slots.len(), 1);
}
