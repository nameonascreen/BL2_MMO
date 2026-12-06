//! Owner: lane V2-FOLIAGE. Tests on invented values (AGENTS.md rule 9): every path, parameter value and distance is
//! made up.

use super::*;
use crate::draw::DrawPlan;
use crate::material::{DiffuseSource, MaterialInfo};
use crate::scene::{
    ActorPose, ComponentPose, HiddenFlags, MaterialStatus, MeshStatus, SceneAssets, SceneMaterial, SceneMesh,
};
use ow_assets::mesh::{MeshAsset, MeshLod, MeshSection, MeshVertex};
use ow_core::units::Rotator;

fn scalars(rows: &[(&str, f32)]) -> Vec<(String, f32)> {
    rows.iter().map(|(n, v)| (n.to_string(), *v)).collect()
}

#[test]
fn wind_needs_both_the_offset_input_and_a_known_parameter() {
    assert_eq!(wind_of(false, &[], None), WindRead::None);
    assert_eq!(wind_of(true, &scalars(&[("p_Other", 2.0)]), None), WindRead::UnknownOffset);
    assert_eq!(wind_of(false, &scalars(&[("p_WindSpeed", 2.0)]), None), WindRead::ParametersWithoutOffset);
    let WindRead::Moves(w) = wind_of(true, &scalars(&[("P_WINDSPEED", 2.0), ("p_WaveScale", 0.5)]), None) else {
        panic!("a wave");
    };
    assert_eq!(w.kind, WindKind::Wave);
    assert_eq!((w.amplitude, w.frequency, w.wavelength), (2.0, 1.0, WAVE_LENGTH_UU));
    assert_eq!(w.direction, WAVE_DIRECTION);
}

#[test]
fn a_hanging_sway_takes_its_power_and_normalised_direction() {
    let read = wind_of(true, &scalars(&[("BaseSwayPower", 0.2), ("TimeStep", 3.0)]), Some([0.0, 0.0, 4.0]));
    let WindRead::Moves(w) = read else { panic!("a sway") };
    assert_eq!(w.kind, WindKind::Hanging);
    assert_eq!((w.amplitude, w.direction), (0.2, [0.0, 0.0, 1.0]));
    assert!((w.frequency - HANGING_FREQUENCY_HZ * 3.0).abs() < 1e-6);
    // A zero or non-positive step falls back to the default.
    let WindRead::Moves(w) = wind_of(true, &scalars(&[("TimeStep", -1.0)]), None) else { panic!() };
    assert_eq!(w.frequency, HANGING_FREQUENCY_HZ);
    assert_eq!(w.direction, [0.0, 1.0, 0.0]);
}

#[test]
fn the_wind_lands_in_the_uniform_after_the_flags() {
    let mut params = vec![0u8; 96];
    let w = Wind { kind: WindKind::Hanging, amplitude: 1.5, frequency: 2.0, wavelength: 0.0, direction: [0.0, 1.0, 0.0], secondary: 0.25 };
    set_wind(&mut params, Some(&w));
    let f = |i: usize| f32::from_le_bytes(params[i * 4..i * 4 + 4].try_into().unwrap());
    assert!(params[..64].iter().all(|b| *b == 0));
    assert_eq!([f(16), f(17), f(18), f(19)], [1.5, 2.0, 0.0, 2.0]);
    assert_eq!([f(20), f(21), f(22), f(23)], [0.0, 1.0, 0.0, 0.25]);
    set_wind(&mut params, None);
    assert!(params.iter().all(|b| *b == 0));
}

fn entry(center: [f32; 3], distance: f32) -> CullEntry {
    CullEntry { batch: BatchKey { mesh: 0, section: 0, material: None, lighting: None, two_sided: true, mirrored: false }, index: 0, center, distance, world: Mat4::IDENTITY }
}

#[test]
fn culling_hides_past_the_distance_and_restores_within_it_writing_only_changes() {
    let plan = PlanFoliage { entries: vec![entry([0.0; 3], 100.0), entry([1000.0, 0.0, 0.0], 100.0)], ..Default::default() };
    let mut gpu = FoliageGpu::new(&plan, &|_, _| Some(176));
    assert_eq!((gpu.len(), gpu.not_uploaded), (2, 0));
    let mut writes: Vec<(u64, bool)> = Vec::new();
    let mut record = |o: u64, b: &[u8]| writes.push((o, b.iter().all(|x| *x == 0)));
    // At the origin: the far one goes, the near one stays (no write for it).
    gpu.cull([0.0; 3], &mut record);
    assert_eq!(gpu.culled, 1);
    // Exactly at the distance stays drawn; nothing changes, nothing is written.
    gpu.cull([0.0, 0.0, 0.0], &mut record);
    gpu.cull([900.0, 0.0, 0.0], &mut record);
    assert_eq!(gpu.culled, 1);
    assert_eq!(writes, vec![(176, true), (176, true), (176, false)]);
    let none = FoliageGpu::new(&plan, &|_, _| None);
    assert_eq!((none.len(), none.not_uploaded), (0, 2));
}

/// A two-triangle mesh from Z 0 to 40.
fn tall_mesh() -> SceneMesh {
    let mut lod = MeshLod::default();
    for p in [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 40.0]] {
        let mut v = MeshVertex::default();
        v.position = p;
        v.normal = [0.0, 0.0, 1.0];
        v.uvs = vec![[0.0, 0.0]];
        lod.vertices.push(v);
    }
    lod.indices = vec![0, 1, 2];
    let mut s = MeshSection::default();
    s.face_count = 1;
    s.max_vertex = 2;
    lod.sections.push(s);
    let mut asset = MeshAsset::default();
    asset.lods.push(lod);
    SceneMesh { holder: None, status: MeshStatus::Decoded(asset), section_materials: vec![Some("Mats.Leaf".into())] }
}

fn info(blend: Blend) -> MaterialInfo {
    MaterialInfo {
        base: None,
        blend_name: None,
        blend,
        lighting_model: None,
        two_sided: Some(true),
        opacity_mask_clip: 0.25,
        cooked_textures: Vec::new(),
        expression_classes: Vec::new(),
        scalars: Vec::new(),
        diffuse: DiffuseSource::None,
        sky: None,
        error: None,
    }
}

#[test]
fn a_foliage_placement_is_drawn_counted_swayed_and_registered_for_culling() {
    let mut scene = Scene::empty("Test_P", SceneAssets::new("."));
    scene.meshes.insert("Meshes.Bush".into(), tall_mesh());
    for m in ["Mats.Leaf", "Mats.Rock"] {
        scene.materials.insert(
            m.into(),
            SceneMaterial { class: "Engine.Material".into(), parent: None, textures: Vec::new(), two_sided: Some(true), status: MaterialStatus::Read },
        );
    }
    let pose = Pose::Attached {
        actor: ActorPose { location: [100.0, 0.0, 0.0], rotation: Rotator::default(), draw_scale: 2.0, draw_scale3d: [1.0; 3] },
        component: ComponentPose { translation: [0.0; 3], rotation: Rotator::default(), scale: 1.0, scale3d: [1.0; 3] },
    };
    let place = |name: &str, material: &str, hidden: bool| Placement {
        path: format!("TheWorld.PersistentLevel.{name}"),
        owner_class: "Engine.StaticMeshActor".into(),
        mesh: "Meshes.Bush".into(),
        pose,
        hidden: HiddenFlags { hidden_game: hidden, owner_hidden: false },
        materials: vec![Some(material.into())],
    };
    let key = |export| ExportKey { level: 0, export };
    scene.placements.insert(key(1), place("Bush", "Mats.Leaf", false));
    scene.placements.insert(key(2), place("HiddenBush", "Mats.Leaf", true));
    scene.placements.insert(key(3), place("Rock", "Mats.Rock", false));
    let mut library = MaterialLibrary::default();
    library.materials.insert("Mats.Leaf".into(), info(Blend::Masked));
    library.materials.insert("Mats.Rock".into(), info(Blend::Opaque));
    let wind = wind_of(true, &scalars(&[("p_WindSpeed", 1.0)]), None);
    library.foliage.materials.insert("Mats.Leaf".into(), FoliageMaterial { used_with_foliage: true, world_position_offset: true, wind });
    library.foliage.materials.insert("Mats.Rock".into(), FoliageMaterial { used_with_foliage: false, world_position_offset: false, wind: WindRead::None });
    library.foliage.cull_distances.insert(key(1), 500.0);
    library.foliage.cull_distances.insert(key(3), 800.0);

    let plan = DrawPlan::build_with(&scene, Some(&library));
    let s = plan.foliage.stats;
    assert_eq!((s.placements, s.on_actors, s.hidden, s.drawn), (2, 2, 1, 1));
    assert_eq!((s.with_distance, s.with_wind, s.other_with_distance), (1, 1, 1));
    assert_eq!((s.sections, s.sections_masked, s.cull_entries), (1, 1, 1));
    assert_eq!(plan.foliage.clips.get(&0.25f32.to_bits()), Some(&1));
    let e = plan.foliage.entries[0];
    // The box centre (5, 5, 20) at draw scale 2 from (100, 0, 0).
    assert_eq!((e.center, e.distance), ([110.0, 10.0, 40.0], 500.0));
    let batch = plan.batches.iter().find(|b| b.key == e.batch).unwrap();
    assert_eq!(batch.instances[e.index as usize].wind, [0.0, 40.0, 0.0]);
    // The wind by slot: the leaf moves, the rock does not.
    let leaf = plan.slots.iter().position(|sl| sl.path == "Mats.Leaf").unwrap();
    let rock = plan.slots.iter().position(|sl| sl.path == "Mats.Rock").unwrap();
    assert!(plan.foliage.wind[leaf].is_some_and(|w| w.kind == WindKind::Wave));
    assert!(plan.foliage.wind[rock].is_none());
    // Without a library nothing is foliage, and instances carry no wind.
    let bare = DrawPlan::build(&scene);
    assert_eq!(bare.foliage.stats, FoliageStats::default());
    assert!(bare.batches.iter().flat_map(|b| &b.instances).all(|i| i.wind == [0.0; 3]));
}

#[test]
fn mesh_bounds_span_every_vertex() {
    let SceneMesh { status: MeshStatus::Decoded(asset), .. } = tall_mesh() else { panic!() };
    let data = MeshData::from_lod("M", &asset.lods[0]).unwrap();
    assert_eq!(mesh_bounds(&data), Some(([0.0, 0.0, 0.0], [10.0, 10.0, 40.0])));
}
