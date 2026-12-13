//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-14): the screen fade (`Camera.FadeAmount` and
//! `FadeColor`, `crate::world::cinematic`): one full-screen triangle in the fade colour at the fade amount, blended
//! over the frame. How the game composites its fade (before or after the UI) is not read: here it covers the world
//! and the first-person view, and the UI is drawn after it (UNVERIFIED).

/// The pass: a pipeline and its colour uniform.
pub struct FadePass {
    pipeline: wgpu::RenderPipeline,
    colour: wgpu::Buffer,
    group: wgpu::BindGroup,
    srgb_target: bool,
}

const SHADER: &str = "
@group(0) @binding(0) var<uniform> colour: vec4<f32>;
@vertex fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4<f32>(p[i], 0.0, 1.0);
}
@fragment fn fs_main() -> @location(0) vec4<f32> { return colour; }
";

/// sRGB byte to linear, for an sRGB target that encodes it again.
fn linear(b: u8) -> f32 {
    crate::colour::srgb_to_linear(f32::from(b) / 255.0)
}

impl FadePass {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> FadePass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("fade"), source: wgpu::ShaderSource::Wgsl(SHADER.into()) });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fade"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("fade"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fade"),
            layout: Some(&pl),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let colour = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fade colour"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fade"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: colour.as_entire_binding() }],
        });
        FadePass { pipeline, colour, group, srgb_target: format.is_srgb() }
    }

    /// Draws the fade over `target`: `amount` 0..1 of `rgb` (sRGB bytes). Nothing at 0.
    pub fn encode(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, amount: f32, rgb: [u8; 3]) {
        let a = amount.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let c = if self.srgb_target { rgb.map(linear) } else { rgb.map(|b| f32::from(b) / 255.0) };
        let bytes: Vec<u8> = [c[0], c[1], c[2], a].iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.colour, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fade"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.draw(0..3, 0..1);
    }
}
