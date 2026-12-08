//! Owner: lane V5-DOF. Tests of depth of field and ambient occlusion on invented values. The drawn test needs a GPU
//! adapter (or the platform's software adapter), so it is `#[ignore]`d in the ordinary run:
//! `cargo test -p ow-host -- --ignored post::dof`.

use super::*;
use crate::executor::block_on;
use crate::post::chain::{EntryKind, Stage};

fn settings(fields: &[(&str, Field)]) -> Settings {
    Settings { fields: fields.iter().map(|(n, f)| (n.to_string(), f.clone())).collect() }
}

fn xyz(x: f32, y: f32, z: f32) -> Field {
    Field::Struct(settings(&[("X", Field::Float(x)), ("Y", Field::Float(y)), ("Z", Field::Float(z))]))
}

fn focus_type(name: &str) -> Field {
    Field::Byte(0, Some(name.into()))
}

/// Invented world settings: depth of field on, focus at 1000 uu, radius 500, exponent 2, far blur up to 0.5.
fn world() -> Settings {
    settings(&[
        ("bOverride_DOF_MinBlurAmount", Field::Bool(false)),
        ("bEnableDOF", Field::Bool(true)),
        ("bAllowAmbientOcclusion", Field::Bool(true)),
        ("DOF_FalloffExponent", Field::Float(2.0)),
        ("DOF_BlurKernelSize", Field::Float(8.0)),
        ("DOF_MaxNearBlurAmount", Field::Float(0.0)),
        ("DOF_MinBlurAmount", Field::Float(0.9)),
        ("DOF_MaxFarBlurAmount", Field::Float(0.5)),
        ("DOF_FocusType", focus_type("FOCUS_Distance")),
        ("DOF_FocusInnerRadius", Field::Float(500.0)),
        ("DOF_FocusDistance", Field::Float(1000.0)),
        ("DOF_FocusPosition", xyz(0.0, 0.0, 0.0)),
    ])
}

fn uber(values: &[(&str, Field)]) -> ChainEffect {
    ChainEffect {
        class: "Engine.UberPostProcessEffect".into(),
        kind: EntryKind::Uber,
        path: "Invented.Chain.Uber".into(),
        show_in_game: Some(true),
        scene_dpg: Some("SDPG_PostProcess".into()),
        use_world_settings: Some(true),
        stage: Stage::AfterScene,
        values: values.iter().map(|(n, f)| (n.to_string(), f.clone())).collect(),
    }
}

fn resolved(s: Settings) -> Resolved {
    Resolved { settings: s, volume: None, settled: true }
}

#[test]
fn unset_switches_leave_the_packages_to_decide() {
    let unset = SystemSettings::default();
    assert_eq!((unset.dof(), unset.ao()), (None, None));
    assert!(unset.line().contains("DepthOfField not set"));
    let off = SystemSettings { depth_of_field: Some(false), ambient_occlusion: Some(true) };
    assert!(off.line().contains("DepthOfField=false") && off.line().contains("AmbientOcclusion=true"));
}

#[test]
fn the_unfocused_fraction_falls_off_from_the_focus_plane_to_its_caps() {
    // Focus 1000, radius 500, exponent 2, min 0, near cap 0.3, far cap 0.5.
    let u = |z: f32| unfocus(z, 1000.0, 500.0, 2.0, 0.0, 0.3, 0.5);
    assert_eq!(u(1000.0), 0.0);
    assert!((u(1250.0) - 0.25).abs() < 1e-6, "half the radius, squared");
    assert_eq!(u(1500.0), 0.5, "at the radius: the far cap (1 capped to 0.5)");
    assert_eq!(u(1.0e30), 0.5, "the sky: the far cap");
    assert!((u(750.0) - 0.25).abs() < 1e-6, "in front, under the near cap");
    assert_eq!(u(100.0), 0.3, "near cap");
    // The minimum lifts every depth, still under the caps.
    assert_eq!(unfocus(1000.0, 1000.0, 500.0, 2.0, 0.1, 0.3, 0.5), 0.1);
    assert_eq!(unfocus(10.0, 1000.0, 500.0, 2.0, 0.1, 0.0, 0.5), 0.0, "a near cap of 0 wins over the minimum");
    // A radius of 0: everything off the plane at its cap.
    assert_eq!(unfocus(1001.0, 1000.0, 0.0, 4.0, 0.0, 0.0, 0.7), 0.7);
    assert_eq!(unfocus(1000.0, 1000.0, 0.0, 4.0, 0.0, 0.0, 0.7), 0.0);
}

#[test]
fn depth_of_field_values_follow_the_override_flags_and_the_switches() {
    let entry = uber(&[("MinBlurAmount", Field::Float(0.0)), ("bOverrideDOFSettings", Field::Bool(false))]);
    let p = DofParams::of(&resolved(world()), Some(&entry), None).unwrap();
    assert_eq!(p.min, 0.0, "bOverride_DOF_MinBlurAmount false: the Uber entry's own value");
    assert_eq!((p.falloff, p.kernel, p.max_far, p.inner_radius, p.focus_distance), (2.0, 8.0, 0.5, 500.0, 1000.0));
    assert!(p.draws() && !p.overridden);
    assert_eq!(p.focus([5.0, 5.0, 5.0]), 1000.0);
    assert!(!DofParams::of(&resolved(world()), Some(&entry), Some(false)).unwrap().draws(), "system switch off");
    assert!(DofParams::of(&resolved(world()), Some(&entry), Some(true)).unwrap().draws());
    let mut off = world();
    off.fields.retain(|(n, _)| n != "bEnableDOF");
    off.fields.push(("bEnableDOF".into(), Field::Bool(false)));
    assert!(!DofParams::of(&resolved(off), Some(&entry), None).unwrap().draws(), "bEnableDOF false");
    let mut no_amount = world();
    for (n, f) in &mut no_amount.fields {
        if n == "DOF_MaxFarBlurAmount" {
            *f = Field::Float(0.0);
        }
    }
    assert!(!DofParams::of(&resolved(no_amount), Some(&entry), None).unwrap().draws(), "no amount");
    // The Uber entry's run-time overrides replace the values where it sets bOverrideDOFSettings.
    let overriding = uber(&[
        ("bOverrideDOFSettings", Field::Bool(true)),
        ("FalloffExponentOverride", Field::Float(1.0)),
        ("BlurKernelSizeOverride", Field::Float(4.0)),
        ("MaxNearBlurAmountOverride", Field::Float(0.2)),
        ("MinBlurAmountOverride", Field::Float(0.0)),
        ("MaxFarBlurAmountOverride", Field::Float(0.6)),
        ("FocusInnerRadiusOverride", Field::Float(100.0)),
        ("FocusDistanceOverride", Field::Float(200.0)),
    ]);
    let o = DofParams::of(&resolved(world()), Some(&overriding), None).unwrap();
    assert!(o.overridden);
    assert_eq!((o.falloff, o.kernel, o.max_near, o.max_far, o.inner_radius, o.focus_distance), (1.0, 4.0, 0.2, 0.6, 100.0, 200.0));
    // A focus position: the distance from the eye.
    let mut pos = world();
    for (n, f) in &mut pos.fields {
        match n.as_str() {
            "DOF_FocusType" => *f = focus_type(FOCUS_POSITION),
            "DOF_FocusPosition" => *f = xyz(300.0, 400.0, 0.0),
            _ => {}
        }
    }
    let p = DofParams::of(&resolved(pos), Some(&entry), None).unwrap();
    assert!((p.focus([0.0; 3]) - 500.0).abs() < 1e-3);
    assert!(DofParams::of(&resolved(Settings::default()), None, None).is_none(), "nothing reads");
}

#[test]
fn the_blur_radius_scales_with_the_view_width() {
    assert_eq!(dof_radius(16.0, 1280).0, 4.0);
    assert_eq!(dof_radius(16.0, 2560).0, 8.0);
    assert_eq!(dof_radius(200.0, 1280).0, 16.0, "capped at a 64 kernel");
    assert!((dof_radius(16.0, 1280).1 - 4.0 / 3.0).abs() < 1e-6);
}

fn ao_entry(show: bool) -> ChainEffect {
    let colour = Field::Struct(settings(&[
        ("R", Field::Float(0.0)),
        ("G", Field::Float(0.0)),
        ("B", Field::Float(0.0)),
        ("A", Field::Float(1.0)),
    ]));
    ChainEffect {
        class: "Engine.AmbientOcclusionEffect".into(),
        kind: EntryKind::AmbientOcclusion,
        path: "Invented.Chain.AO".into(),
        show_in_game: Some(show),
        scene_dpg: Some("SDPG_World".into()),
        use_world_settings: Some(false),
        stage: Stage::of(Some("SDPG_World")),
        values: [
            ("OcclusionColor", colour),
            ("OcclusionPower", Field::Float(2.0)),
            ("OcclusionScale", Field::Float(4.0)),
            ("OcclusionBias", Field::Float(0.5)),
            ("MinOcclusion", Field::Float(0.2)),
            ("OcclusionRadius", Field::Float(30.0)),
            ("OcclusionAttenuation", Field::Float(0.0)),
            ("OcclusionQuality", Field::Byte(0, Some("AO_High".into()))),
            ("OcclusionFadeoutMinDistance", Field::Float(100.0)),
            ("OcclusionFadeoutMaxDistance", Field::Float(300.0)),
            ("HaloDistanceThreshold", Field::Float(10.0)),
            ("HaloDistanceScale", Field::Float(0.5)),
            ("HaloOcclusion", Field::Float(1.0)),
            ("FilterSize", Field::Float(0.0)),
        ]
        .into_iter()
        .map(|(n, f)| (n.to_string(), f))
        .collect(),
    }
}

#[test]
fn ambient_occlusion_draws_only_where_every_switch_allows_it() {
    assert_eq!(Stage::of(Some("SDPG_World")), Stage::AfterWorld, "the world group: before the view model");
    let r = resolved(world());
    let p = AoParams::of(&ao_entry(true), &r, None).unwrap();
    assert!(p.draws() && p.not_drawn().is_empty());
    assert_eq!(samples(&p.quality), 16);
    assert!(!AoParams::of(&ao_entry(false), &r, None).unwrap().draws(), "bShowInGame false");
    assert!(!AoParams::of(&ao_entry(true), &r, Some(false)).unwrap().draws(), "system switch off");
    let mut disallowed = world();
    for (n, f) in &mut disallowed.fields {
        if n == "bAllowAmbientOcclusion" {
            *f = Field::Bool(false);
        }
    }
    assert!(!AoParams::of(&ao_entry(true), &resolved(disallowed), None).unwrap().draws(), "bAllowAmbientOcclusion false");
    let mut filtered = ao_entry(true);
    for (n, f) in &mut filtered.values {
        if n == "FilterSize" {
            *f = Field::Float(3.0);
        }
    }
    assert_eq!(AoParams::of(&filtered, &r, None).unwrap().not_drawn().len(), 1, "a filter is named as not drawn");
}

#[test]
fn occlusion_maps_through_power_scale_bias_minimum_and_fade() {
    let p = AoParams::of(&ao_entry(true), &resolved(world()), None).unwrap();
    // scale 4 * o^2 - 0.5: o = 0.25 gives 0 (no darkening), o = 0.5 gives 0.5, o = 1 gives 1 (clamped to min 0.2).
    assert_eq!(ao_visibility(0.25, 0.0, &p), 1.0);
    assert!((ao_visibility(0.5, 0.0, &p) - 0.5).abs() < 1e-6);
    assert!((ao_visibility(1.0, 0.0, &p) - 0.2).abs() < 1e-6);
    // Fade from 100 to 300 uu: halfway gives half the darkening, past the end none.
    assert!((ao_visibility(1.0, 200.0, &p) - 0.6).abs() < 1e-6);
    assert_eq!(ao_visibility(1.0, 300.0, &p), 1.0);
    // Halo: threshold 10 + 0.5 * z.
    assert_eq!(sample_occlusion(0.0, 100.0, &p), 0.0, "not in front");
    assert_eq!(sample_occlusion(50.0, 100.0, &p), 1.0, "within 60 uu");
    assert!((sample_occlusion(62.0, 100.0, &p) - 0.2).abs() < 1e-6, "2 past the threshold: 1 / (1 + 4)");
}

#[test]
fn the_inverse_undoes_an_eye_relative_projection() {
    let near = 1.0;
    let proj = crate::frame::perspective_reverse_z_infinite(70.0, 16.0 / 9.0, near).unwrap();
    // An invented view: the camera axes swapped onto wgpu's (x right = Y, y up = Z, z forward = X), eye moved to 0.
    let swap = Mat4 { cols: [[0.0, 0.0, 1.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]] };
    let back_off = Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [-1000.0, 2000.0, -300.0, 1.0]] };
    let view = swap.mul(&back_off);
    let vp = proj.mul(&view);
    let rel = eye_relative(&vp, [1000.0, -2000.0, 300.0]);
    let inv = inverse(&rel).unwrap();
    let p = [40.0, 25.0, -10.0, 1.0];
    let clip = rel.apply(p);
    let back = inv.apply(clip);
    for i in 0..3 {
        assert!((back[i] / back[3] - p[i]).abs() < 1e-3, "{back:?}");
    }
    // The eye-relative point is the world point moved by the eye.
    let world = vp.apply([1040.0, -1975.0, 290.0, 1.0]);
    assert!((world[3] - clip[3]).abs() < 1e-2 && (world[2] - clip[2]).abs() < 1e-4);
    assert!(inverse(&Mat4 { cols: [[0.0; 4]; 4] }).is_none());
}

fn headless() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()
}

#[test]
#[ignore = "needs a GPU adapter or the software fallback"]
fn a_far_stripe_blurs_and_a_focused_one_stays_sharp() {
    let Some((device, queue)) = headless() else {
        eprintln!("no adapter: skipped");
        return;
    };
    const N: u32 = 32;
    let colour = |label| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        })
    };
    let (input, output) = (colour("in"), colour("out"));
    // Vertical stripes: white on odd columns (half float 1.0 = 0x3C00), black on even ones.
    let mut bytes = vec![0u8; (N * N * 8) as usize];
    for y in 0..N {
        for x in 0..N {
            let v: u16 = if x % 2 == 1 { 0x3C00 } else { 0 };
            let at = ((y * N + x) * 8) as usize;
            for c in 0..3 {
                bytes[at + c * 2..at + c * 2 + 2].copy_from_slice(&v.to_le_bytes());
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
    // Depth: the top half at the focus (z = 1000 with near 1: depth 0.001), the bottom half empty sky (0).
    let depth_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: N, height: N, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: crate::render::DEPTH_FORMAT,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    // A depth texture cannot be written by a copy: a full-screen draw writes each pixel's depth.
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            format!(
                "{FULLSCREEN}\n@fragment fn fs(@builtin(position) p: vec4<f32>) -> @builtin(frag_depth) f32 {{ return select(0.0, 0.001, p.y < {}.0); }}",
                N / 2
            )
            .into(),
        ),
    });
    let fill = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: crate::render::DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[] }),
        multiview_mask: None,
        cache: None,
    });
    let depth_view = depth_texture.create_view(&Default::default());
    // view_proj with near 1 in its third row (crate::post::outline::near_plane).
    let vp = Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]] };
    let r = resolved(world());
    let entry = uber(&[("MinBlurAmount", Field::Float(0.0))]);
    let frame = PostFrame { device: &device, queue: &queue, size: (N, N), depth: &depth_view, view_proj: &vp, eye: [0.0; 3], settings: &r, foreground: None };
    let handle = DofHandle::default();
    handle.request_census();
    let mut pass = DofPass::new(&device, Some(entry), None, handle.clone());
    assert!(pass.active(&frame));
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(N * N * 8),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut p = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        p.set_pipeline(&fill);
        p.draw(0..3, 0..1);
    }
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
    let [dof, ao] = handle.read(&device).unwrap();
    let dof = dof.unwrap();
    assert!(ao.is_none(), "no AO pass ran");
    assert_eq!((dof.pixels, dof.touched), (u64::from(N * N), u64::from(N * N / 2)), "the sky half is blurred");
    assert!((dof.peak - 0.5).abs() < 1e-6);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let data = slice.get_mapped_range().unwrap();
    let red = |x: u32, y: u32| {
        let at = ((y * N + x) * 8) as usize;
        u16::from_le_bytes([data[at], data[at + 1]])
    };
    assert_eq!((red(4, 4), red(5, 4)), (0, 0x3C00), "the focused half is untouched");
    let (a, b) = (red(4, 24), red(5, 24));
    assert!(a != 0 && b != 0x3C00, "the far half is mixed toward grey: {a:#x} {b:#x}");
    // With the system switch off the pass is skipped.
    let mut off = DofPass::new(&device, Some(uber(&[])), Some(false), DofHandle::default());
    assert!(!off.active(&frame));
}
