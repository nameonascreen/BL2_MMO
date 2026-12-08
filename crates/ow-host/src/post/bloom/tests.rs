//! Owner: lane V5-BLOOM. Tests of the bloom on invented values. The drawn test needs a GPU adapter (or the
//! platform's software adapter), so it is `#[ignore]`d in the ordinary run: `cargo test -p ow-host -- --ignored
//! post::bloom`.

use super::*;
use crate::executor::block_on;
use crate::post::chain::{EntryKind, Settings, Stage};

fn settings(fields: &[(&str, Field)]) -> Settings {
    Settings { fields: fields.iter().map(|(n, f)| (n.to_string(), f.clone())).collect() }
}

fn tint(r: f32, g: f32, b: f32) -> Field {
    Field::Struct(settings(&[("R", Field::Float(r)), ("G", Field::Float(g)), ("B", Field::Float(b)), ("A", Field::Float(1.0))]))
}

/// Invented world settings: bloom on, scale 2, threshold 1.5, a reddish tint, screen blend threshold 10, kernel 24.
fn world() -> Settings {
    settings(&[
        ("bEnableBloom", Field::Bool(true)),
        ("Bloom_Scale", Field::Float(2.0)),
        ("Bloom_Threshold", Field::Float(1.5)),
        ("Bloom_Tint", tint(1.0, 0.5, 0.25)),
        ("Bloom_ScreenBlendThreshold", Field::Float(10.0)),
        ("DOF_BlurBloomKernelSize", Field::Float(24.0)),
    ])
}

#[test]
fn the_bright_pass_keeps_the_part_above_the_threshold_by_the_largest_component() {
    assert_eq!(bright([0.9, 0.5, 0.2], 1.0), [0.0; 3], "below the threshold: nothing");
    let b = bright([4.0, 2.0, 0.0], 2.0);
    // m = 4, k = (4 - 2) / 4: the hue is kept.
    assert_eq!(b, [2.0, 1.0, 0.0]);
    assert_eq!(bright([0.0; 3], 0.0), [0.0; 3]);
}

#[test]
fn the_screen_blend_stops_at_its_threshold() {
    let b = [1.0, 1.0, 1.0];
    assert_eq!(screen_blend([0.0; 3], b, 10.0), [1.0; 3]);
    // Luminance 5 of threshold 10: half the bloom.
    let s = screen_blend([5.0; 3], b, 10.0);
    assert!(s.iter().all(|x| (x - 5.5).abs() < 1e-4), "{s:?}");
    assert_eq!(screen_blend([20.0; 3], b, 10.0), [20.0; 3], "above the threshold: none");
    assert_eq!(screen_blend([0.0; 3], b, 0.0), [0.0; 3]);
}

#[test]
fn the_radius_scales_with_the_view_width_and_is_capped() {
    let (r, s) = gaussian(16.0, 1.0, 1280);
    assert_eq!(r, 4.0);
    assert!((s - 4.0 / 3.0).abs() < 1e-6);
    assert_eq!(gaussian(16.0, 1.0, 2560).0, 8.0);
    assert_eq!(gaussian(200.0, 1.0, 1280).0, 16.0, "capped at a 64 kernel");
    assert_eq!(gaussian(200.0, 3.0, 1280).0, 48.0, "the cap is before the size scale");
    assert_eq!(gaussian(200.0, 3.0, 3840).0, MAX_TAPS as f32, "bounded by the shader's taps");
    assert_eq!(small_size((1281, 720)), (321, 180));
    assert_eq!(small_size((1, 1)), (1, 1));
}

#[test]
fn params_take_the_kernel_by_override_and_fall_back_when_unread() {
    let r = Resolved { settings: world(), volume: None, settled: true };
    let p = BloomParams::of(&r, None).unwrap();
    assert_eq!((p.kernel, p.kernel_read), (24.0, true));
    assert_eq!(p.settings.tint, [1.0, 0.5, 0.25, 1.0]);
    assert!(p.draws());
    assert_eq!((p.gaussians, p.gaussians_read), (FALLBACK_GAUSSIANS, false));
    let mut s = world();
    s.fields.retain(|(n, _)| n != "DOF_BlurBloomKernelSize");
    let p = BloomParams::of(&Resolved { settings: s, volume: None, settled: true }, None).unwrap();
    assert_eq!((p.kernel, p.kernel_read), (FALLBACK_KERNEL, false));
    // An Uber entry that does not take the world settings draws its own values.
    let uber = ChainEffect {
        class: "Engine.UberPostProcessEffect".into(),
        kind: EntryKind::Uber,
        path: "invented".into(),
        show_in_game: Some(true),
        scene_dpg: None,
        use_world_settings: Some(false),
        stage: Stage::AfterScene,
        values: vec![
            ("BloomScale".into(), Field::Float(0.0)),
            ("BlurBloomKernelSize".into(), Field::Float(8.0)),
            ("SceneMultiplier".into(), Field::Float(3.0)),
            ("BloomWeightSmall".into(), Field::Float(0.5)),
            ("BloomSizeScaleSmall".into(), Field::Float(0.25)),
            ("BloomWeightMedium".into(), Field::Float(0.0)),
            ("BloomSizeScaleMedium".into(), Field::Float(1.0)),
            ("BloomWeightLarge".into(), Field::Float(0.0)),
            ("BloomSizeScaleLarge".into(), Field::Float(3.0)),
        ],
    };
    let p = BloomParams::of(&r, Some(&uber)).unwrap();
    assert_eq!((p.settings.scale, p.kernel, p.scene_multiplier), (0.0, 8.0, Some(3.0)));
    assert_eq!((p.gaussians[0], p.gaussians_read), ((0.5, 0.25), true));
    assert!(!p.draws(), "scale 0 draws nothing");
}

fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

/// IEEE 754 half-float bits of the invented values the tests draw.
fn half(x: f32) -> u16 {
    match x {
        0.0 => 0,
        1.2 => 0x3CCD,
        8.0 => 0x4800,
        _ => panic!("no half for {x}"),
    }
}

/// IEEE 754 half-float bits to f32 (normal numbers and zero; the public format).
fn from_half(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1F);
    let frac = f32::from(h & 0x3FF);
    if exp == 0 {
        return sign * frac * 2f32.powi(-24);
    }
    sign * (1.0 + frac / 1024.0) * 2f32.powi(exp - 15)
}

const N: u32 = 32;

/// Runs the pass over a 32x32 black image with a 2x2 square of `bright` at (8, 8); returns the output's linear RGB
/// per pixel and the census.
fn draw_square(device: &wgpu::Device, queue: &wgpu::Queue, bright: f32, s: Settings) -> (Vec<[f32; 3]>, BloomCensus) {
    let texture = |usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage,
            view_formats: &[],
        })
    };
    let input = texture(wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST);
    let output = texture(wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let mut bytes = vec![0u8; (N * N * 8) as usize];
    for y in 8..10 {
        for x in 8..10 {
            let at = ((y * N + x) * 8) as usize;
            for c in 0..3 {
                bytes[at + c * 2..at + c * 2 + 2].copy_from_slice(&half(bright).to_le_bytes());
            }
            bytes[at + 6..at + 8].copy_from_slice(&0x3C00u16.to_le_bytes());
        }
    }
    queue.write_texture(
        input.as_image_copy(),
        &bytes,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(N * 8), rows_per_image: Some(N) },
        wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
    );
    let depth = device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let vp = crate::frame::Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]] };
    let resolved = Resolved { settings: s, volume: None, settled: true };
    let frame = PostFrame { device, queue, size: (N, N), depth: &depth, view_proj: &vp, eye: [0.0; 3], settings: &resolved, foreground: None }; // Lane V5-DOF: foreground
    let (mut pass, handle) = BloomPass::new(device, None);
    handle.request_census();
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(N * N * 8),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    pass.encode(&frame, &mut encoder, &input.create_view(&Default::default()), &output.create_view(&Default::default()));
    encoder.copy_texture_to_buffer(
        output.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(N * 8), rows_per_image: Some(N) },
        },
        wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let census = handle.read(device).unwrap().unwrap();
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = slice.get_mapped_range().unwrap();
    let rgb = data
        .chunks_exact(8)
        .map(|p| [0, 1, 2].map(|c| from_half(u16::from_le_bytes([p[c * 2], p[c * 2 + 1]]))))
        .collect();
    (rgb, census)
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn a_bright_square_blooms_and_a_dim_one_does_not() {
    let Some((device, queue)) = headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    let at = |rgb: &[[f32; 3]], x: u32, y: u32| rgb[(y * N + x) as usize];
    // Above the threshold (1.5): the black pixels around the square get light, leaning to the tint's red.
    let (rgb, c) = draw_square(&device, &queue, 8.0, world());
    let near = at(&rgb, 11, 9);
    assert!(near[0] > 0.0 && near[0] > near[1] && near[1] > near[2], "tinted glow near the square: {near:?}");
    assert_eq!(at(&rgb, 30, 30), [0.0; 3], "nothing far away");
    assert!(at(&rgb, 8, 8)[0] >= 8.0, "the square keeps its value and receives bloom");
    assert_eq!((c.pixels, c.above_one, c.above_threshold), (1024, 4, 4));
    assert!(c.receiving > 4 && (c.peak - 8.0).abs() < 1e-3, "{c:?}");
    // Below the threshold (1.2 is above 1 but below 1.5): no glow.
    let (rgb, c) = draw_square(&device, &queue, 1.2, world());
    assert_eq!(at(&rgb, 11, 9), [0.0; 3]);
    assert_eq!((c.above_one, c.above_threshold, c.receiving), (4, 0, 0));
    // Disabled: passes through.
    let mut off = world();
    off.fields[0].1 = Field::Bool(false);
    let (rgb, c) = draw_square(&device, &queue, 8.0, off);
    assert_eq!(at(&rgb, 11, 9), [0.0; 3]);
    assert!((at(&rgb, 8, 8)[0] - 8.0).abs() < 1e-3);
    assert_eq!(c.receiving, 0);
}
