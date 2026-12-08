//! Lane V5-AA tests: synthetic values only (rule 9). The drawn test needs a wgpu adapter (or the platform's software
//! adapter), so it is `#[ignore]`d in the ordinary run: `cargo test -p ow-host -- --ignored post::aa`.

use super::*;
use crate::post::chain::{EntryKind, Resolved, Stage};
use crate::executor::block_on;

fn entry(show: Option<bool>) -> ChainEffect {
    ChainEffect {
        class: "Engine.FXAAEffect".into(),
        kind: EntryKind::Fxaa,
        path: "Invented.Chain:FXAAEffect_0".into(),
        show_in_game: show,
        scene_dpg: Some("SDPG_PostProcess".into()),
        use_world_settings: None,
        stage: Stage::AfterScene,
        values: vec![("InventedQuality".into(), Field::Float(2.0))],
    }
}

#[test]
fn luma_is_monotone_in_range_and_the_plain_gamma_two_luma_when_dark() {
    let mut last = -1.0;
    for i in 0..200 {
        let v = i as f32 * 0.25;
        let l = luma([v, v, v]);
        assert!((0.0..1.0).contains(&l) && l > last, "{v}: {l}");
        last = l;
    }
    assert_eq!(luma([-1.0, -1.0, -1.0]), 0.0);
    // Dark values: close to FXAA's sqrt of luminance.
    let l = luma([0.01, 0.01, 0.01]);
    assert!((l - 0.01f32.sqrt()).abs() < 0.001, "{l}");
    // Green weighs most.
    assert!(luma([0.0, 1.0, 0.0]) > luma([1.0, 0.0, 0.0]) && luma([1.0, 0.0, 0.0]) > luma([0.0, 0.0, 1.0]));
}

#[test]
fn the_early_exit_follows_the_documented_thresholds() {
    // Flat: skipped.
    assert!(skips(0.5, [0.5; 4]));
    // Under the minimum threshold in the dark.
    assert!(skips(0.02, [0.02, 0.02, 0.02, 0.09]));
    // A hard edge: filtered.
    assert!(!skips(0.0, [0.0, 0.0, 0.0, 0.9]));
    // Relative threshold in the bright: 0.1 of contrast under a 0.9 maximum is below 0.166 * 0.9.
    assert!(skips(0.8, [0.8, 0.8, 0.8, 0.9]));
    assert!(!skips(0.6, [0.6, 0.6, 0.6, 0.9]));
}

#[test]
fn the_option_takes_the_environment_then_the_entry_then_the_host_default() {
    let e = entry(Some(true));
    assert!(AaOption::of(None, Some(&e)).enabled);
    assert!(!AaOption::of(Some("off"), Some(&e)).enabled);
    assert!(!AaOption::of(Some(" 0 "), Some(&e)).enabled);
    assert!(AaOption::of(Some("ON"), Some(&entry(Some(false)))).enabled, "the environment wins");
    assert!(!AaOption::of(None, Some(&entry(Some(false)))).enabled, "bShowInGame false");
    assert!(AaOption::of(None, Some(&entry(None))).enabled, "unread bShowInGame: the host default");
    assert!(!AaOption::of(None, None).enabled, "no entry");
    let odd = AaOption::of(Some("maybe"), Some(&e));
    assert!(odd.enabled && odd.reason.contains("not understood"));
}

#[test]
fn the_entry_line_names_every_property() {
    let line = entry_line(Some(&entry(Some(true))));
    assert!(line.contains("bShowInGame true") && line.contains("SDPG_PostProcess") && line.contains("InventedQuality=2"));
    assert_eq!(entry_line(None), "no FXAAEffect entry in the chain");
}

#[test]
fn the_handle_switches_and_says_why() {
    let h = AaHandle::new(&AaOption { enabled: true, reason: "test".into() });
    assert!(h.enabled() && h.view_line().starts_with("FXAA on (test)"));
    h.set_enabled(false);
    assert!(!h.enabled() && h.view_line().starts_with("FXAA off (set while running)"));
}

fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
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
const ONE: u16 = 0x3C00;

/// Runs the pass over a 32x32 image: black, with white (1.0) where `white(x, y)`. Returns the output's red channel.
fn draw(device: &wgpu::Device, queue: &wgpu::Queue, white: &dyn Fn(u32, u32) -> bool) -> Vec<f32> {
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
    for y in 0..N {
        for x in 0..N {
            let at = ((y * N + x) * 8) as usize;
            if white(x, y) {
                for c in 0..3 {
                    bytes[at + c * 2..at + c * 2 + 2].copy_from_slice(&ONE.to_le_bytes());
                }
            }
            bytes[at + 6..at + 8].copy_from_slice(&ONE.to_le_bytes());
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
    let resolved = Resolved { settings: Default::default(), volume: None, settled: true };
    let frame = PostFrame { device, queue, size: (N, N), depth: &depth, view_proj: &vp, eye: [0.0; 3], settings: &resolved, foreground: None };
    let (mut pass, handle) = FxaaPass::new(device, &AaOption { enabled: true, reason: "test".into() });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(N * N * 8),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let input_view = input.create_view(&Default::default());
    let output_view = output.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    pass.encode(&frame, &mut encoder, &input_view, &output_view);
    // Twice with the same input: the bind group is reused.
    pass.encode(&frame, &mut encoder, &input_view, &output_view);
    assert_eq!(pass.groups.len(), 1);
    assert_eq!(handle.drawn(), 2);
    encoder.copy_texture_to_buffer(
        output.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(N * 8), rows_per_image: Some(N) },
        },
        wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = slice.get_mapped_range().unwrap();
    data.chunks_exact(8).map(|p| from_half(u16::from_le_bytes([p[0], p[1]]))).collect()
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn a_stair_edge_is_smoothed_and_flat_areas_and_straight_edges_are_kept() {
    let Some((device, queue)) = headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    let at = |r: &[f32], x: u32, y: u32| r[(y * N + x) as usize];
    // A shallow staircase: white below the line y = x / 4 (steps four pixels long).
    let stairs = draw(&device, &queue, &|x, y| y * 4 > x + 32);
    let between = stairs.iter().filter(|v| **v > 0.02 && **v < 0.98).count();
    assert!(between > 8, "the staircase's pixels get in-between values: {between}");
    assert_eq!(at(&stairs, 2, 30), 1.0, "deep inside the white area: unchanged");
    assert_eq!(at(&stairs, 30, 1), 0.0, "deep inside the black area: unchanged");
    // A flat image: every pixel unchanged.
    let flat = draw(&device, &queue, &|_, _| true);
    assert!(flat.iter().all(|v| *v == 1.0));
    // A straight vertical edge: FXAA moves only by its sub-pixel term there, which is zero on a clean straight edge
    // (the 3x3 average equals the centre's side), so both sides keep their values at least two pixels away.
    let edge = draw(&device, &queue, &|x, _| x >= 16);
    assert_eq!((at(&edge, 13, 10), at(&edge, 18, 10)), (0.0, 1.0));
}
