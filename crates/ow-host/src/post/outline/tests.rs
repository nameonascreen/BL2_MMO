//! Owner: lane V5-OUTLINE. Tests of the outline's settings, measure and pass on invented values. The drawn tests need
//! a GPU adapter (or the platform's software adapter), so they are `#[ignore]`d in the ordinary run and started with
//! `cargo test -p ow-host -- --ignored post::outline`.

use super::*;
use crate::draw::{Batch, BatchKey, DrawPlan, Instance, MaterialSlot, MeshData, SectionRange, Vertex};
use crate::executor::block_on;
use crate::frame::{self, Affine};
use crate::material::Blend;
use crate::render::{Lighting, SceneRenderer};
use ow_assets::texture::TextureAsset;
use ow_core::units::Rotator;

#[test]
fn the_crease_measure_is_zero_on_any_plane_and_high_at_a_crease() {
    // Affine runs (a plane's near / z in screen space), flat and sloped, near and far.
    for (a, step) in [(0.5, 0.0), (0.5, 0.01), (1.0e-4, 3.0e-6), (0.02, -0.001)] {
        assert!(crease(a, a + step, a + 2.0 * step, 1.0e-9) < 1.0e-3, "{a} {step}");
    }
    // A crease: the slope turns.
    assert!(crease(0.10, 0.11, 0.11, 1.0e-9) > 0.9);
    // A silhouette: a near surface beside a far one.
    assert!(crease(0.001, 0.001, 0.2, 1.0e-9) > 0.9);
    // A gentle bend scores low.
    assert!(crease(0.100, 0.110, 0.1205, 1.0e-9) < 0.1);
    // All far (the sky's cleared depth) scores nothing, without a division by zero.
    assert_eq!(crease(0.0, 0.0, 0.0, 0.0), 0.0);
}

#[test]
fn settings_follow_their_source() {
    let read = EdgeSettings {
        h_axis: 3.0,
        ..EdgeSettings::RECORDED
    };
    let with = |source| OutlineInputs {
        source,
        ..OutlineInputs::default()
    };
    assert_eq!(with(SettingsSource::Read(read)).settings(), Some(read));
    assert_eq!(with(SettingsSource::NotRead).settings(), Some(EdgeSettings::RECORDED));
    assert_eq!(
        with(SettingsSource::Failed("x".into())).settings(),
        Some(EdgeSettings::RECORDED)
    );
    assert_eq!(with(SettingsSource::NoEntry).settings(), None);
    let hidden = EdgeSettings {
        show_in_game: false,
        ..read
    };
    assert_eq!(with(SettingsSource::Read(hidden)).settings(), None);
}

#[test]
fn spacing_is_a_whole_number_of_pixels() {
    let at = |texel_offset| EdgeSettings { texel_offset, ..EdgeSettings::RECORDED }.spacing();
    assert_eq!(at(2.0), 2);
    assert_eq!(at(2.6), 3);
    assert_eq!(at(0.25), 1);
    assert_eq!(at(f32::NAN), 1);
    assert_eq!(at(1.0e9), 64);
}

#[test]
fn the_near_plane_is_read_from_the_view_projection() {
    let camera = crate::camera::FlyCamera::at([10.0, -20.0, 30.0], Rotator { pitch: 1000, yaw: 5000, roll: 0 });
    let vp = camera.view_projection(64, 48).unwrap();
    assert!((near_plane(&vp) - crate::camera::NEAR).abs() < 1.0e-4);
    let bad = Mat4 { cols: [[0.0; 4]; 4] };
    assert_eq!(near_plane(&bad), crate::camera::NEAR);
}

#[test]
fn the_uniform_holds_sixteen_floats_in_order() {
    let bytes = params_bytes(&EdgeSettings::RECORDED, 10.0);
    assert_eq!(bytes.len() as u64, PARAMS_BYTES);
    let f = |i: usize| f32::from_le_bytes(bytes[i * 4..i * 4 + 4].try_into().unwrap());
    assert_eq!((f(0), f(1), f(2), f(3)), (2.0, 5.0, 1.2, 1.2));
    assert_eq!((f(4), f(5), f(6), f(7)), (2.0, 1.0, 0.0, 65000.0));
    assert_eq!(f(11), 10.0);
}

#[test]
fn opt_outs_are_matched_by_path() {
    let inputs = OutlineInputs {
        disabled: vec!["Mats.Grass".into()],
        ..OutlineInputs::default()
    };
    assert!(inputs.is_disabled("Mats.Grass"));
    assert!(!inputs.is_disabled("Mats.Wall"));
    assert!(inputs.summary().contains("1 opt out"));
}

// Drawn tests.

type Errors = std::sync::Arc<std::sync::Mutex<Vec<String>>>;

fn headless() -> Option<(wgpu::Device, wgpu::Queue, Errors)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        force_fallback_adapter: false,
        ..Default::default()
    }))
    .ok()?;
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

/// An invented square in the local YZ plane, `half` uu from its centre to each side, facing -X (toward a camera on
/// -X), both windings so culling never hides it.
fn square(half: f32) -> MeshData {
    let normal = [-1.0, 0.0, 0.0];
    let vertices = [[0.0, -half, -half], [0.0, half, -half], [0.0, half, half], [0.0, -half, half]]
        .map(|position| Vertex {
            position,
            normal,
            uv: [0.5, 0.5],
            lightmap_uv: [0.0, 0.0],
        })
        .to_vec();
    MeshData {
        path: format!("Meshes.Square{half}"),
        vertices,
        indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2],
        sections: vec![SectionRange {
            first_index: 0,
            index_count: 12,
        }],
        lightmap_uvs: false,
        lod: 0, // Lane V2-CULL hook
    }
}

fn slot(path: &str) -> MaterialSlot {
    MaterialSlot {
        path: path.into(),
        diffuse: Vec::new(),
        constant: Some([1.0, 1.0, 1.0]),
        blend: Blend::Opaque,
        unlit: true,
        clip: crate::material::DEFAULT_CLIP,
        sky: None,
        tint: [1.0; 3],
        specular: Default::default(), // Lane V1-SPEC
        translucent: Default::default(),
        master: Default::default(), // Lane V1-MASTERS
    }
}

/// A large white wall 1000 uu ahead and a small white square 300 uu ahead, centred, both unlit, the square drawn
/// with material slot 1 (opted out when `opt_out`).
fn scene(opt_out: bool) -> DrawPlan {
    let at = |x: f32| -> Affine {
        frame::Placement::new([x, 0.0, 0.0], Rotator::default(), 1.0, [1.0; 3])
            .affine()
            .unwrap()
    };
    let key = |mesh, material| BatchKey {
        mesh,
        section: 0,
        material: Some(material),
        lighting: None,
        two_sided: true,
        mirrored: false,
    };
    DrawPlan {
        meshes: vec![square(5000.0), square(40.0)],
        slots: vec![slot("Mats.Wall"), slot("Mats.Square")],
        lightings: Vec::new(),
        batches: vec![
            Batch {
                key: key(0, 0),
                instances: vec![Instance::new(&at(1000.0))],
            },
            Batch {
                key: key(1, 1),
                instances: vec![Instance::new(&at(300.0))],
            },
        ],
        stats: Default::default(),
        outline: OutlineInputs {
            disabled: if opt_out { vec!["Mats.Square".into()] } else { Vec::new() },
            ..OutlineInputs::default()
        },
        post: Default::default(), // Lane V5-CHAIN hook
        terrain_layers: Default::default(),
        normals: Default::default(),
        vertex_colour: Default::default(), // Lane V1-VCOLOR
        emissive: Default::default(), // lane V1-EMISSIVE
        animated: Default::default(), // lane V1-ANIM
        movers: Default::default(), // Lane V2-MOVERS
        foliage: Default::default(), // Lane V2-FOLIAGE
        cull: Default::default(), // Lane V2-CULL
    }
}

/// The rows of a 64x64 capture of `plan` from the origin facing +X.
fn capture(device: &wgpu::Device, queue: &wgpu::Queue, plan: &DrawPlan) -> Vec<u8> {
    let mut none = |_: &str| -> Result<TextureAsset, String> { Err("no texture".into()) };
    let mut r = SceneRenderer::new(device, queue, wgpu::TextureFormat::Rgba8Unorm, plan, Lighting::viewer(), &mut none)
        .unwrap();
    let camera = crate::camera::FlyCamera::at([0.0; 3], Rotator::default());
    let vp = camera.view_projection(64, 64).unwrap();
    r.capture(device, queue, (64, 64), &vp, [0.0; 3]).unwrap()
}

/// The darkest pixel's red channel on row 32, and the red channel at a column.
fn row(rgba: &[u8], y: usize) -> Vec<u8> {
    (0..64).map(|x| rgba[(y * 64 + x) * 4]).collect()
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn ink_outlines_a_silhouette_and_leaves_flat_surfaces_clean() {
    let Some((device, queue, errors)) = headless() else {
        eprintln!("no adapter; skipped");
        return;
    };
    let rgba = capture(&device, &queue, &scene(false));
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    let middle = row(&rgba, 32);
    // The wall's and the square's interiors stay white; somewhere on the row the silhouette is inked dark.
    assert!(middle[2] > 200 && middle[32] > 200, "{middle:?}");
    assert!(middle.iter().any(|&v| v < 60), "no ink on {middle:?}");
    // A row above the square crosses only the flat wall: no ink.
    assert!(row(&rgba, 4).iter().all(|&v| v > 200), "{:?}", row(&rgba, 4));
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn an_opted_out_material_is_not_outlined() {
    let Some((device, queue, errors)) = headless() else {
        eprintln!("no adapter; skipped");
        return;
    };
    let rgba = capture(&device, &queue, &scene(true));
    assert!(errors.lock().unwrap().is_empty(), "{:?}", errors.lock().unwrap());
    assert!(row(&rgba, 32).iter().all(|&v| v > 200), "{:?}", row(&rgba, 32));
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn no_entry_in_the_chain_draws_no_ink() {
    let Some((device, queue, _)) = headless() else {
        eprintln!("no adapter; skipped");
        return;
    };
    let mut plan = scene(false);
    plan.outline.source = SettingsSource::NoEntry;
    let rgba = capture(&device, &queue, &plan);
    assert!(row(&rgba, 32).iter().all(|&v| v > 200), "{:?}", row(&rgba, 32));
}
