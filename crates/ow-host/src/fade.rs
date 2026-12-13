//! BL2_MMO fork (AI-assisted, Claude Code; decision 2026-12-12-14): the screen fade (`Camera.FadeAmount` and
//! `FadeColor`, `crate::world::cinematic`): one full-screen triangle in the fade colour at the fade amount, blended
//! over the frame. How the game composites its fade (before or after the UI) is not read: here it covers the world
//! and the first-person view, and the UI is drawn after it (UNVERIFIED).

/// The pass: a pipeline and its colour uniform.
pub struct FadePass {
    pipeline: wgpu::RenderPipeline,
    /// BL2_MMO fork (decision 2026-12-13-04): the colour-scale pass: the frame times the colour (`src x dst`).
    multiply: wgpu::RenderPipeline,
    scale_colour: wgpu::Buffer,
    scale_group: wgpu::BindGroup,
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
        let make = |label: &str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&pl),
                vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: Some(blend), write_mask: wgpu::ColorWrites::COLOR })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let multiply_component =
            wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::Src, operation: wgpu::BlendOperation::Add };
        let multiply = make("colour scale", wgpu::BlendState { color: multiply_component, alpha: wgpu::BlendComponent::OVER });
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
        let scale_colour = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("colour scale"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scale_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("colour scale"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: scale_colour.as_entire_binding() }],
        });
        FadePass { pipeline, multiply, scale_colour, scale_group, colour, group, srgb_target: format.is_srgb() }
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

impl FadePass {
    /// BL2_MMO fork (decision 2026-12-13-04): multiplies `target` by the linear colour `scale` (a Matinee colour-scale
    /// track). A factor above 1 cannot brighten here (the blend clamps the source to 0..1: UNVERIFIED against the
    /// game's post-process, which scales in HDR). Nothing when the scale is 1.
    pub fn encode_scale(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, scale: [f32; 3]) {
        if scale.iter().all(|v| (v - 1.0).abs() < 1e-3) {
            return;
        }
        let bytes: Vec<u8> = [scale[0].max(0.0), scale[1].max(0.0), scale[2].max(0.0), 1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.scale_colour, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("colour scale"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.multiply);
        pass.set_bind_group(0, &self.scale_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

impl FadePass {
    /// BL2_MMO fork (decision 2026-12-13-06): black over everything of a `size` window outside `rect` (x, y, w, h):
    /// a constrained camera's bars, each a scissored full-screen triangle in opaque black.
    pub fn encode_bars(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, size: (u32, u32), rect: (u32, u32, u32, u32)) {
        let bars = bar_rects(size, rect);
        if bars.is_empty() {
            return;
        }
        let bytes: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        queue.write_buffer(&self.colour, 0, &bytes);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("letterbox"),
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
        for (x, y, w, h) in bars {
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..3, 0..1);
        }
    }
}

/// The (at most two) bars of a `size` window around `rect`, as (x, y, w, h), empty ones left out.
fn bar_rects(size: (u32, u32), rect: (u32, u32, u32, u32)) -> Vec<(u32, u32, u32, u32)> {
    let (w, h) = size;
    let (x, y, rw, rh) = rect;
    let mut out = Vec::new();
    if rw < w {
        out.push((0, 0, x.min(w), h));
        out.push(((x + rw).min(w), 0, w - (x + rw).min(w), h));
    }
    if rh < h {
        out.push((0, 0, w, y.min(h)));
        out.push((0, (y + rh).min(h), w, h - (y + rh).min(h)));
    }
    out.retain(|r| r.2 > 0 && r.3 > 0);
    out
}

/// The bars painted black on a captured RGBA8 frame (decision 2026-12-13-06).
pub fn bars_rgba(rgba: &mut [u8], size: (u32, u32), rect: (u32, u32, u32, u32)) {
    for (x, y, w, h) in bar_rects(size, rect) {
        for row in y..y + h {
            for col in x..x + w {
                let i = (row as usize * size.0 as usize + col as usize) * 4;
                if let Some(px) = rgba.get_mut(i..i + 3) {
                    px.fill(0);
                }
            }
        }
    }
}

/// The colour scale on a captured RGBA8 (sRGB) frame, in linear light (decision 2026-12-13-04).
pub fn scale_rgba(rgba: &mut [u8], scale: [f32; 3]) {
    if scale.iter().all(|v| (v - 1.0).abs() < 1e-3) {
        return;
    }
    for px in rgba.chunks_exact_mut(4) {
        for (c, k) in px.iter_mut().take(3).zip(scale) {
            let lin = crate::colour::srgb_to_linear(f32::from(*c) / 255.0) * k.clamp(0.0, 1.0);
            *c = (crate::colour::linear_to_srgb(lin) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// The fade painted onto a captured RGBA8 (sRGB) frame, blended in linear light as the window's pass is on an sRGB
/// target (BL2_MMO fork, decision 2026-12-12-14).
pub fn blend_rgba(rgba: &mut [u8], amount: f32, rgb: [u8; 3]) {
    let a = amount.clamp(0.0, 1.0);
    if a <= 0.0 {
        return;
    }
    let to_lin = |v: u8| crate::colour::srgb_to_linear(f32::from(v) / 255.0);
    let colour = rgb.map(to_lin);
    for px in rgba.chunks_exact_mut(4) {
        for (c, target) in px.iter_mut().take(3).zip(colour) {
            let mixed = to_lin(*c) * (1.0 - a) + target * a;
            *c = (crate::colour::linear_to_srgb(mixed) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_full_fade_is_the_colour_and_none_leaves_the_frame() {
        let mut px = [10u8, 200, 30, 255];
        super::blend_rgba(&mut px, 0.0, [0, 0, 0]);
        assert_eq!(px, [10, 200, 30, 255]);
        super::blend_rgba(&mut px, 1.0, [0, 0, 0]);
        assert_eq!(px, [0, 0, 0, 255]);
    }
}
