//! Owner: lane R8-UPRENDER. The block-compressed upload on invented BC1 / BC3 textures (rule 9): the chain rule and
//! copy layout without a GPU, and, `#[ignore]`d like `render::tests`, an upload read back against the CPU decode.

use super::*;

/// An invented PF_DXT1 or PF_DXT5 texture with mips of the given sizes, read with its blocks kept.
fn block_texture(format: &str, sizes: &[(u32, u32)]) -> TextureAsset {
    use ow_package::package::Package;
    use ow_package::testkit::{PackageBuilder, words};
    let block = if format == "PF_DXT5" { 16 } else { 8 };
    let mut b = PackageBuilder::new_empty();
    b.names(["None"]);
    let class = b.add_import("Core", "Class", 0, "Texture2D");
    let mut payload = words(&[0]);
    let detail = b.fname("EPixelFormat", 0);
    let value = b.fname(format, 0);
    payload.extend(b.tag_detail("Format", "ByteProperty", &detail, &value));
    payload.extend(b.none());
    payload.extend(vec![0u8; 16]);
    payload.extend(words(&[sizes.len() as u32]));
    for (n, &(w, h)) in sizes.iter().enumerate() {
        let bytes = w.div_ceil(4) * h.div_ceil(4) * block;
        payload.extend(words(&[0, bytes, bytes, 0]));
        // Opaque colour blocks: colour0 (0xf800, red) above colour1 (0x001f, blue), invented indices.
        for i in 0..bytes / block {
            if block == 16 {
                payload.extend([255u8, 255, 0, 0, 0, 0, 0, 0]);
            }
            payload.extend([0x00, 0xf8, 0x1f, 0x00, (i as u8) ^ (n as u8), 0x1b, 0xe4, 0x55]);
        }
        payload.extend(words(&[w, h]));
    }
    b.add_export(class, "Probe", payload);
    let package = Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap();
    ow_assets::texture::read_texture_blocks(
        &package,
        1,
        4,
        &ow_package::props::NoArrayTypes,
        std::path::Path::new("."),
        ow_assets::texture::Missing::Fail,
    )
    .unwrap()
}

#[test]
fn a_bc_chain_needs_a_block_aligned_first_mip_and_halving_sizes() {
    let t = block_texture("PF_DXT1", &[(8, 8), (4, 4), (2, 2), (1, 1)]);
    assert_eq!(bc_mip_chain(&t, 8192), [0, 1, 2, 3]);
    // The device's limit skips the 8x8 mip; a 4x4 first mip is still whole blocks.
    assert_eq!(bc_mip_chain(&t, 4), [1, 2, 3]);
    // Below 4x4 the first mip is not a whole block: the RGBA8 path.
    assert_eq!(bc_mip_chain(&t, 2), Vec::<usize>::new());
    let odd = block_texture("PF_DXT5", &[(12, 6), (6, 3)]);
    assert_eq!(bc_mip_chain(&odd, 8192), Vec::<usize>::new());
    let gap = block_texture("PF_DXT5", &[(16, 8), (4, 2)]);
    assert_eq!(bc_mip_chain(&gap, 8192), [0]);
    // A texture holding pixels has no BC chain.
    assert_eq!(bc_mip_chain(&t.clone().decode_blocks().unwrap(), 8192), Vec::<usize>::new());
}

#[test]
fn block_compression_is_asked_for_on_hardware_unless_set() {
    assert!(wants_bc(None, false));
    assert!(!wants_bc(None, true));
    assert!(!wants_bc(Some("0"), false));
    assert!(wants_bc(Some("1"), true));
    assert!(wants_bc(Some("yes"), false));
}

#[test]
fn a_small_mip_copies_as_one_whole_block() {
    assert_eq!(copy_layout(8, 8, 8), (16, 2, (8, 8)));
    assert_eq!(copy_layout(2, 2, 16), (16, 1, (4, 4)));
    assert_eq!(copy_layout(1, 1, 8), (8, 1, (4, 4)));
    assert_eq!(wgpu_format(CompressedFormat::Bc1, true), wgpu::TextureFormat::Bc1RgbaUnormSrgb);
    assert_eq!(wgpu_format(CompressedFormat::Bc3, false), wgpu::TextureFormat::Bc3RgbaUnorm);
}

/// A device with block-compressed textures, `None` where the adapter has none.
fn bc_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = crate::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    // Forced on whatever the adapter (a software one samples blocks too, only slower).
    let features = adapter.features() & wgpu::Features::TEXTURE_COMPRESSION_BC;
    if features.is_empty() {
        return None;
    }
    crate::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        ..Default::default()
    }))
    .ok()
}

/// Copies mip 0 of an 8x8 `Rgba8Unorm`-sampled texture into an RGBA8 image by a render of one full-screen pass.
fn sample_back(device: &wgpu::Device, queue: &wgpu::Queue, view: &wgpu::TextureView) -> Vec<u8> {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: None,
        source: wgpu::ShaderSource::Wgsl(
            "@group(0) @binding(0) var t: texture_2d<f32>;
             @vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
                 let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
                 return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
             }
             @fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
                 return textureLoad(t, vec2<i32>(p.xy), 0);
             }"
            .into(),
        ),
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: None,
        vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::TextureFormat::Rgba8Unorm.into())],
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }],
    });
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * 8,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let tv = target.create_view(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &tv,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(8) },
        },
        wgpu::Extent3d { width: 8, height: 8, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = readback.slice(..).get_mapped_range().expect("the readback maps");
    (0..8).flat_map(|y| data[y * 256..y * 256 + 32].to_vec()).collect()
}

#[test]
#[ignore = "needs a GPU adapter with block-compressed textures"]
fn a_bc_upload_samples_as_the_cpu_decode() {
    let Some((device, queue)) = bc_device() else {
        eprintln!("no adapter with block-compressed textures; skipped");
        return;
    };
    for format in ["PF_DXT1", "PF_DXT5"] {
        let t = block_texture(format, &[(8, 8), (4, 4), (2, 2), (1, 1)]);
        let up = upload_texture(&device, &queue, &t, false, 8192).unwrap();
        assert!(up.bc && up.opaque);
        assert_eq!(up.bytes, (if format == "PF_DXT5" { 16 } else { 8 }) * (4 + 1 + 1 + 1));
        let sampled = sample_back(&device, &queue, &up.texture.create_view(&Default::default()));
        let cpu = t.decode_blocks().unwrap();
        // The hardware may round an interpolated palette entry by a step from the CPU decoder.
        for (a, b) in sampled.iter().zip(&cpu.mips[0].rgba) {
            assert!(a.abs_diff(*b) <= 2, "{format}: {a} vs {b}");
        }
    }
}
