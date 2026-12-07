//! Owner: lane V2-TERRAINLAYERS. Tests of the terrain layer blend on invented values only (AGENTS.md rule 9). The drawn
//! test needs a GPU adapter (or the platform's software adapter), so it is `#[ignore]`d in the ordinary run and started
//! with `cargo test -p ow-host -- --ignored terrain::layers`.

use super::*;
use crate::draw::{Batch, BatchKey, Instance, MaterialSlot};
use crate::executor::block_on;
use crate::frame;
use crate::material::Blend;
use crate::render::{Lighting, SceneRenderer};
use ow_assets::scene::{
    ActorPose, TerrainActor, TerrainLayerInfo, TerrainLayerMaterial, TerrainMapping, TerrainWeight, TerrainWeights,
};
use ow_assets::terrain::Heightfield;
use ow_core::units::Rotator;

fn mapping(kind: &str, scale: f32, rotation: f32, pan: (f32, f32)) -> TerrainMapping {
    TerrainMapping {
        kind: Some(kind.into()),
        scale: Some(scale),
        rotation: Some(rotation),
        pan_u: Some(pan.0),
        pan_v: Some(pan.1),
    }
}

fn close(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn the_mapping_properties_pick_a_plane_scale_turn_and_pan() {
    let [u, v] = property_rows(&mapping("TMT_XY", 4.0, 0.0, (0.0, 0.0)));
    assert!(close(u, [0.25, 0.0, 0.0, 0.0]) && close(v, [0.0, 0.25, 0.0, 0.0]));
    let [u, v] = property_rows(&mapping("TMT_XZ", 2.0, 0.0, (0.0, 0.0)));
    assert!(close(u, [0.5, 0.0, 0.0, 0.0]) && close(v, [0.0, 0.0, 0.5, 0.0]));
    let [u, v] = property_rows(&mapping("TMT_YZ", 1.0, 0.0, (0.0, 0.0)));
    assert!(close(u, [0.0, 1.0, 0.0, 0.0]) && close(v, [0.0, 0.0, 1.0, 0.0]));
    // A quarter turn sends x to v and y to -u; the pan is added last.
    let [u, v] = property_rows(&mapping("TMT_XY", 1.0, 90.0, (0.5, 0.25)));
    assert!(close(u, [0.0, -1.0, 0.0, 0.5]) && close(v, [1.0, 0.0, 0.0, 0.25]));
    // A zero scale reads as 1; an auto type as XY.
    let [u, _] = property_rows(&mapping("TMT_Auto", 0.0, 0.0, (0.0, 0.0)));
    assert!(close(u, [1.0, 0.0, 0.0, 0.0]));
}

#[test]
fn a_cooked_matrix_gives_its_columns() {
    let m = [[2.0, 3.0, 0.0, 0.0], [5.0, 7.0, 0.0, 0.0], [11.0, 13.0, 1.0, 0.0], [17.0, 19.0, 0.0, 1.0]];
    let [u, v] = mapping_rows(&m);
    assert_eq!(u, [2.0, 5.0, 11.0, 17.0]);
    assert_eq!(v, [3.0, 7.0, 13.0, 19.0]);
    assert!(!pure_scale(&m));
    let pure = [[2.0, 0.0, 0.0, 0.0], [0.0, 3.0, 0.0, 0.0], [0.0, 0.0, 9.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
    assert!(pure_scale(&pure));
}

fn layer_material(tm: &str, material: Option<&str>, scale: f32) -> TerrainLayerMaterial {
    TerrainLayerMaterial {
        terrain_material: tm.into(),
        material: material.map(Into::into),
        local_to_mapping: Some([[0.0; 4]; 4]),
        mapping: mapping("TMT_XY", scale, 0.0, (0.0, 0.0)),
    }
}

/// An invented 5 x 5 terrain (4 x 4 patches, tessellation 1) with two layers: weight 0 is full over the first patch
/// along +X, half at the middle and 0 over the last, weight 1 the rest.
fn terrain() -> TerrainActor {
    let row0 = [255u8, 255, 128, 0, 0];
    let w0: Vec<u8> = (0..5).flat_map(|_| row0).collect();
    let w1: Vec<u8> = w0.iter().map(|w| 255 - w).collect();
    TerrainActor {
        path: "Level.Terrain_0".into(),
        pose: ActorPose { location: [0.0; 3], rotation: Rotator::default(), draw_scale: 1.0, draw_scale3d: [100.0; 3] },
        components: 1,
        field: Ok(Heightfield { width: 5, height: 5, heights: vec![32768; 25], flags: vec![0; 25] }),
        layer_material: Some(("Mats.Red".into(), None)),
        layers: vec![
            TerrainLayerInfo {
                name: "Red".into(),
                hidden: false,
                materials: vec![layer_material("TMats.Red", Some("Mats.Red"), 2.0)],
            },
            TerrainLayerInfo {
                name: "Green".into(),
                hidden: false,
                materials: vec![layer_material("TMats.Green", Some("Mats.Green"), 4.0)],
            },
        ],
        weights: Ok(TerrainWeights {
            tessellation: 1,
            width: 5,
            height: 5,
            alpha_maps: 2,
            weights: vec![
                TerrainWeight { terrain_material: "TMats.Red".into(), texture: "Level.W0".into(), data: w0 },
                TerrainWeight { terrain_material: "TMats.Green".into(), texture: "Level.W1".into(), data: w1 },
            ],
        }),
    }
}

#[test]
fn weighted_materials_pair_with_their_layer_by_path() {
    let t = terrain();
    let mut stats = LayerStats::default();
    let mut slots = |path: &str| Some(if path == "Mats.Red" { 3 } else { 4 });
    let blend = plan_blend(&t, 7, &mut slots, &mut stats).unwrap();
    assert_eq!(blend.mesh, 7);
    assert_eq!(blend.grid, (5, 5));
    assert_eq!(blend.layers.len(), 2);
    assert_eq!(blend.layers[0].slot, Some(3));
    assert_eq!(blend.layers[1].slot, Some(4));
    assert_eq!(blend.layers[1].weight_texture, "Level.W1");
    // The zero cooked matrix gives way to the properties: the green layer tiles every 4 patches.
    assert!(close(blend.layers[1].mapping[0], [0.25, 0.0, 0.0, 0.0]));
    assert_eq!((stats.blended, stats.weights_blended, stats.cooked_mappings), (1, 2, 0));
    assert_eq!(weight_sums(&blend), (25, 25, 25, 0, 255, 255));
}

#[test]
fn unpaired_unread_and_extra_weights_are_counted() {
    let mut stats = LayerStats::default();
    let mut slots = |_: &str| None;
    // A weight whose terrain material is in no layer is not drawn; a layer whose material did not read is grey.
    let mut t = terrain();
    if let Ok(w) = &mut t.weights {
        w.weights[1].terrain_material = "TMats.Elsewhere".into();
    }
    let blend = plan_blend(&t, 0, &mut slots, &mut stats).unwrap();
    assert_eq!(blend.layers.len(), 1);
    assert_eq!((stats.weights_unpaired, stats.grey_layers), (1, 1));
    // Weights that did not read leave the terrain to its first layer.
    let mut t = terrain();
    t.weights = Err("refused".into());
    assert!(plan_blend(&t, 0, &mut slots, &mut stats).is_none());
    assert_eq!(stats.single_layer, 1);
    // Past MAX_LAYERS.
    let mut t = terrain();
    if let Ok(w) = &mut t.weights {
        let first = w.weights[0].clone();
        w.weights = vec![first; MAX_LAYERS + 3];
    }
    let mut stats = LayerStats::default();
    let blend = plan_blend(&t, 0, &mut slots, &mut stats).unwrap();
    assert_eq!(blend.layers.len(), MAX_LAYERS);
    assert_eq!(stats.weights_over_limit, 3);
}

#[test]
fn a_weight_texture_is_cropped_to_the_grid_from_its_corner() {
    // A 4 x 4 texture whose red channel is 10 x row + column.
    let rgba: Vec<u8> = (0..16u8).flat_map(|k| [10 * (k / 4) + k % 4, 0, 0, 255]).collect();
    assert_eq!(weight_crop(4, 4, &rgba, (3, 2)), Some(vec![0, 1, 2, 10, 11, 12]));
    assert_eq!(weight_crop(4, 4, &rgba, (5, 2)), None, "a grid wider than the texture");
}

#[test]
fn resampling_and_mips_keep_a_flat_colour() {
    let one = vec![40u8, 80, 120, 255];
    let up = resample(&one, 1, 1, 4, 2);
    assert_eq!(up.len(), 4 * 2 * 4);
    assert!(up.chunks_exact(4).all(|p| p == [40, 80, 120, 255]));
    let same = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
    assert_eq!(resample(&same, 2, 1, 2, 1), same);
    let mips = box_mips(up, 4, 2);
    let sizes: Vec<(u32, u32)> = mips.iter().map(|m| (m.0, m.1)).collect();
    assert_eq!(sizes, vec![(4, 2), (2, 1), (1, 1)]);
    assert_eq!(mips[2].2, vec![40, 80, 120, 255]);
}

#[test]
fn the_uniform_holds_the_grid_and_each_layer() {
    let t = terrain();
    let mut stats = LayerStats::default();
    let blend = plan_blend(&t, 0, &mut |_| Some(0), &mut stats).unwrap();
    let bytes = blend_bytes(&blend, &[[1.0, 0.5, 0.25], [1.0; 3]]);
    assert_eq!(bytes.len(), BLEND_BYTES);
    let f = |k: usize| f32::from_le_bytes(bytes[4 * k..4 * k + 4].try_into().unwrap());
    assert_eq!([f(0), f(1), f(2), f(3)], [1.0, 5.0, 5.0, 2.0]);
    // Layer 0: u row (1 / 2 along x), v row, colour.
    assert_eq!([f(4), f(5), f(6), f(7)], [0.5, 0.0, 0.0, 0.0]);
    assert_eq!([f(8), f(9), f(10), f(11)], [0.0, 0.5, 0.0, 0.0]);
    assert_eq!([f(12), f(13), f(14), f(15)], [1.0, 0.5, 0.25, 1.0]);
}

/// A device with no window: the preferred adapter, else the software fallback.
fn headless() -> Option<(wgpu::Device, wgpu::Queue, std::sync::Arc<std::sync::Mutex<Vec<String>>>)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()
    .or_else(|| {
        block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: true,
            ..Default::default()
        }))
        .ok()
    })?;
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    let errors = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = std::sync::Arc::clone(&errors);
    device.on_uncaptured_error(std::sync::Arc::new(move |e: wgpu::Error| {
        if let Ok(mut list) = sink.lock() {
            list.push(e.to_string());
        }
    }));
    Some((device, queue, errors))
}

fn constant(path: &str, colour: [f32; 3]) -> MaterialSlot {
    MaterialSlot {
        path: path.into(),
        diffuse: Vec::new(),
        constant: Some(colour),
        blend: Blend::Opaque,
        unlit: false,
        clip: crate::material::DEFAULT_CLIP,
        sky: None,
        tint: [1.0; 3],
        specular: Default::default(), // Lane V1-SPEC
        translucent: Default::default(),
        master: Default::default(), // Lane V1-MASTERS
    }
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn two_layers_blend_by_their_weights_when_drawn() {
    let Some((device, queue, errors)) = headless() else {
        eprintln!("no adapter");
        return;
    };
    let t = terrain();
    let field = t.field.clone().unwrap();
    let mesh = crate::draw::terrain_mesh("Level.Terrain_0", &field).unwrap();
    let mut stats = LayerStats::default();
    let blend = plan_blend(&t, 0, &mut |p| Some(if p == "Mats.Red" { 0 } else { 1 }), &mut stats).unwrap();
    let affine = frame::Placement::new([0.0; 3], Rotator::default(), 1.0, [100.0; 3]).affine().unwrap();
    let plan = DrawPlan {
        meshes: vec![mesh],
        slots: vec![constant("Mats.Red", [1.0, 0.0, 0.0]), constant("Mats.Green", [0.0, 1.0, 0.0])],
        lightings: Vec::new(),
        batches: vec![Batch {
            key: BatchKey { mesh: 0, section: 0, material: Some(0), lighting: None, two_sided: true, mirrored: false },
            instances: vec![Instance::new(&affine)],
        }],
        stats: Default::default(),
        outline: Default::default(),
        post: Default::default(), // Lane V5-CHAIN hook
        terrain_layers: PlanLayers { blends: vec![blend], stats, light: Default::default() }, // light: lane V2-TERRAINLIGHT
        normals: Default::default(),
        vertex_colour: Default::default(), // Lane V1-VCOLOR
        emissive: Default::default(), // lane V1-EMISSIVE
        animated: Default::default(), // lane V1-ANIM
        movers: Default::default(), // Lane V2-MOVERS
        foliage: Default::default(), // Lane V2-FOLIAGE
        cull: Default::default(), // Lane V2-CULL
    };
    let mut none = |_: &str| -> Result<TextureAsset, String> { Err("no texture".into()) };
    let mut r = SceneRenderer::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, &plan, Lighting::viewer(), &mut none)
        .unwrap();
    assert_eq!(r.terrain_layers.upload.terrains, 1);
    assert_eq!(r.terrain_layers.upload.constant, 2);
    assert_eq!(r.terrain_layers.upload.weights_undecoded, 2, "the cooked weights stand in");
    // Straight down over the terrain's middle (200, 200), high enough to see all of it.
    let camera = crate::camera::FlyCamera::at([200.0, 200.0, 500.0], Rotator { pitch: -16000, yaw: 0, roll: 0 });
    let vp = camera.view_projection(64, 64).unwrap();
    let rgba = r.capture(&device, &queue, (64, 64), &vp, [200.0, 200.0, 500.0]).unwrap();
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    let px = |x: usize, y: usize| {
        let k = (y * 64 + x) * 4;
        [rgba[k], rgba[k + 1], rgba[k + 2]]
    };
    eprintln!("column 32: {:?}", (0..64).step_by(4).map(|y| px(32, y)).collect::<Vec<_>>());
    let centre = px(32, 32);
    assert!(centre[0] > 100 && centre[1] > 100 && centre[2] < 60, "a mix at the middle: {centre:?}");
    let pixels: Vec<[u8; 3]> = (0..64 * 64).map(|k| px(k % 64, k / 64)).collect();
    assert!(pixels.iter().any(|p| p[0] > 200 && p[1] < 80), "red where weight 0 is full");
    assert!(pixels.iter().any(|p| p[1] > 200 && p[0] < 80), "green where weight 1 is full");
}
