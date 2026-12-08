//! Owner: lane V5-AA (BL2_MMO fork, visual parity plan). Anti-aliasing: the chain's `FXAAEffect` entry, the game's
//! "FXAA" option, drawn as a post pass over the HDR image in the entry's own slot of the post-process chain.
//!
//! AI-assisted (Claude Code). The filter is written from NVIDIA's published description of FXAA 3.11 (Timothy
//! Lottes, "FXAA", NVIDIA white paper, 2009-2011, and the public FXAA 3.11 header's "quality" PC path: its edge test,
//! sub-pixel term, edge-end search and its documented default preset and tuning values); it is the public algorithm,
//! not anything taken from the game. The rest is written from the packages as lane V5-CHAIN's reader decodes them,
//! from the install's localisation text and from the wgpu 30 API; not from any listing or shader dump. No bl-sdk live
//! read and no REA decode were available to this lane (neither is installed on this machine). Decision:
//! `docs/decisions/2026-12/2026-12-08-*-fxaa-*`.
//!
//! **What the game says** (2026-12-08, this machine's copy of the install):
//! - The menu text offers "FXAA" as an On/Off system option ("smoothes jagged edges", off "for better performance")
//!   next to a separate "anti-aliasing" (multisample) entry. The option's system-settings key and its default are in
//!   the player's own engine settings file, which this copy does not carry (it holds only the default game settings
//!   file, with no FXAA key): **UNVERIFIED**.
//! - The gameplay post-process chain (lane V5-CHAIN's [`crate::post::outline::CHAIN`]) holds an `Engine.FXAAEffect`
//!   entry third of four: after the edge detection, before the Uber entry (bloom, colour grade, tone mapping). The
//!   census line `chain effect 2` prints its `bShowInGame`, `SceneDPG` and every property its class declares.
//!
//! **Where in the frame**: in the entry's slot ([`EntryKind::Fxaa`]), so after the whole scene, the first-person view
//! model (drawn into the HDR image before the after-the-scene slots, lane V2-VIEWMODEL) and the light shafts' and
//! Uber entry's predecessors, and *before* bloom and the colour grade, as the chain's order reads; the HUD and
//! overlay are drawn after the chain and are not filtered. Whether BL2's renderer runs the entry at that point of the
//! chain or moves it after tone mapping (FXAA is designed for display-range colour) is native and not read:
//! **UNVERIFIED**.
//!
//! **The filter** ([`SHADER`], one full-screen pass): FXAA 3.11's quality path at its documented default preset
//! (12: [`STEPS`]) and default tuning ([`SUBPIX`], [`EDGE_THRESHOLD`], [`EDGE_THRESHOLD_MIN`]). FXAA wants luma in a
//! perceptual range of 0..1; the chain's image is linear HDR (values above 1 kept), so the host compresses luminance
//! with `l / (1 + l)` before FXAA's documented gamma-2 approximation (a square root), [`luma`]: monotone, 0..1, and
//! the plain FXAA luma for dark values. That compression is a host choice: **UNVERIFIED**. Rec. 709 luminance weights
//! ([`LUMA`]) are a host choice, as lanes V5-BLOOM and V4-FLARES make it. The blend itself moves the sample position
//! and reads the HDR colour bilinearly, as FXAA does, so colours keep their linear values.
//!
//! **The option** ([`AaOption`]): on unless the environment's `OW_FXAA` says `0`, `off` or `false`, or the chain's
//! entry has `bShowInGame` false; [`AaHandle::set_enabled`] switches it while running. Off, the chain skips the pass
//! ([`PostPass::active`]): no draw, no target swap, the image byte-identical to having no pass. The default "on" is a
//! host choice: **UNVERIFIED** against the game's default.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::post::chain::{ChainEffect, Field, PostFrame, PostPass, SCENE_FORMAT};

/// FXAA 3.11's documented default sub-pixel amount (`fxaaQualitySubpix`, "0.75 - default amount of filtering").
pub const SUBPIX: f32 = 0.75;
/// FXAA 3.11's documented default edge threshold (`fxaaQualityEdgeThreshold`, "0.166 - default").
pub const EDGE_THRESHOLD: f32 = 0.166;
/// FXAA 3.11's documented default minimum edge threshold (`fxaaQualityEdgeThresholdMin`, "0.0833 - default").
pub const EDGE_THRESHOLD_MIN: f32 = 0.0833;
/// FXAA 3.11's default quality preset (12): the edge-end search's step lengths in pixels, one sample each way per
/// step.
pub const STEPS: [f32; 5] = [1.0, 1.5, 2.0, 4.0, 12.0];
/// Rec. 709 luminance weights (host choice, as lanes V5-BLOOM and V4-FLARES).
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// The environment variable that switches the option.
pub const ENV: &str = "OW_FXAA";

/// The luma FXAA tests and searches with (module documentation): Rec. 709 luminance, compressed `l / (1 + l)`, then
/// FXAA's gamma-2 approximation. The shader's `fxaa_luma` is the same.
pub fn luma(rgb: [f32; 3]) -> f32 {
    let l = (rgb[0] * LUMA[0] + rgb[1] * LUMA[1] + rgb[2] * LUMA[2]).max(0.0);
    (l / (1.0 + l)).sqrt()
}

/// Whether FXAA 3.11's early exit leaves a pixel untouched: the local contrast (the largest minus the smallest luma
/// of the pixel and its four neighbours) is under `max(EDGE_THRESHOLD_MIN, largest * EDGE_THRESHOLD)`.
pub fn skips(centre: f32, neighbours: [f32; 4]) -> bool {
    let max = neighbours.iter().fold(centre, |a, &b| a.max(b));
    let min = neighbours.iter().fold(centre, |a, &b| a.min(b));
    max - min < EDGE_THRESHOLD_MIN.max(max * EDGE_THRESHOLD)
}

/// What the option is and why ([`AaOption::of`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AaOption {
    pub enabled: bool,
    pub reason: String,
}

impl AaOption {
    /// The option from the environment's value `env` (`OW_FXAA`) and the chain's entry `effect`.
    pub fn of(env: Option<&str>, effect: Option<&ChainEffect>) -> AaOption {
        let shown = effect.and_then(|e| e.show_in_game);
        match env.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if matches!(v.as_str(), "0" | "off" | "false" | "no") => {
                AaOption { enabled: false, reason: format!("{ENV}={v}") }
            }
            Some(v) if matches!(v.as_str(), "1" | "on" | "true" | "yes") => {
                AaOption { enabled: true, reason: format!("{ENV}={v}") }
            }
            _ if effect.is_none() => AaOption { enabled: false, reason: "the chain has no FXAAEffect entry".into() },
            _ if shown == Some(false) => {
                AaOption { enabled: false, reason: "the chain's FXAAEffect entry has bShowInGame false".into() }
            }
            Some(v) => AaOption { enabled: true, reason: format!("{ENV}={v} not understood, host default on") },
            None => AaOption { enabled: true, reason: "host default on (UNVERIFIED against the game's)".into() },
        }
    }

    /// From the process environment.
    pub fn from_env(effect: Option<&ChainEffect>) -> AaOption {
        AaOption::of(std::env::var(ENV).ok().as_deref(), effect)
    }
}

/// The entry's values, one line (the census): `bShowInGame`, `SceneDPG`, and every property its class declares below
/// `Engine.PostProcessEffect`.
pub fn entry_line(effect: Option<&ChainEffect>) -> String {
    let Some(e) = effect else { return "no FXAAEffect entry in the chain".into() };
    let values: Vec<String> = e
        .values
        .iter()
        .map(|(n, f)| match f {
            Field::Float(x) => format!("{n}={x}"),
            Field::Bool(b) => format!("{n}={b}"),
            Field::Int(i) => format!("{n}={i}"),
            Field::Byte(b, Some(name)) => format!("{n}={name}({b})"),
            Field::Byte(b, None) => format!("{n}={b}"),
            Field::Text(t) | Field::Other(t) => format!("{n}={t}"),
            Field::Struct(_) => format!("{n}=(struct)"),
        })
        .collect();
    format!(
        "{} ({}), bShowInGame {}, SceneDPG {}, {} own properties{}{}",
        e.class,
        e.path,
        e.show_in_game.map_or("unread".into(), |b| b.to_string()),
        e.scene_dpg.as_deref().unwrap_or("unread"),
        values.len(),
        if values.is_empty() { "" } else { ": " },
        values.join(" ")
    )
}

/// The handle the renderer keeps on the pass: the option, and how many frames it filtered.
#[derive(Debug, Clone)]
pub struct AaHandle {
    enabled: Arc<AtomicBool>,
    drawn: Arc<AtomicU64>,
    reason: Arc<std::sync::Mutex<String>>,
}

impl AaHandle {
    fn new(option: &AaOption) -> AaHandle {
        AaHandle {
            enabled: Arc::new(AtomicBool::new(option.enabled)),
            drawn: Arc::new(AtomicU64::new(0)),
            reason: Arc::new(std::sync::Mutex::new(option.reason.clone())),
        }
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Switches the option (the next frame).
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
        if let Ok(mut r) = self.reason.lock() {
            *r = "set while running".into();
        }
    }

    /// Frames the pass has filtered.
    pub fn drawn(&self) -> u64 {
        self.drawn.load(Ordering::Relaxed)
    }

    /// One line for a capture view.
    pub fn view_line(&self) -> String {
        let reason = self.reason.lock().map(|r| r.clone()).unwrap_or_default();
        format!(
            "FXAA {} ({reason}); {} frames filtered; FXAA 3.11 quality preset 12, subpix {SUBPIX}, edge threshold \
             {EDGE_THRESHOLD}, min {EDGE_THRESHOLD_MIN}",
            if self.enabled() { "on" } else { "off" },
            self.drawn()
        )
    }
}

/// The filter (module documentation). Steps follow the FXAA 3.11 description; names are the host's.
pub const SHADER: &str = r#"
// Lane V5-AA (crate::post::aa): FXAA 3.11 quality path, written from NVIDIA's public description.
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const SUBPIX: f32 = 0.75;
const EDGE_THRESHOLD: f32 = 0.166;
const EDGE_THRESHOLD_MIN: f32 = 0.0833;
const STEP_COUNT: i32 = 5;
const STEPS: array<f32, 5> = array<f32, 5>(1.0, 1.5, 2.0, 4.0, 12.0);

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn fxaa_luma(c: vec3<f32>) -> f32 {
    let l = max(dot(c, LUMA), 0.0);
    return sqrt(l / (1.0 + l));
}

fn luma_at(uv: vec2<f32>) -> f32 {
    return fxaa_luma(textureSampleLevel(src, samp, uv, 0.0).rgb);
}

fn luma_off(uv: vec2<f32>, rcp: vec2<f32>, x: f32, y: f32) -> f32 {
    return luma_at(uv + vec2<f32>(x, y) * rcp);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(src));
    let rcp = 1.0 / size;
    let uv = pos.xy * rcp;
    let centre = textureLoad(src, vec2<i32>(pos.xy), 0);

    // Local contrast over the pixel and its four neighbours; low contrast leaves the pixel as it is.
    let l_m = fxaa_luma(centre.rgb);
    var l_n = luma_off(uv, rcp, 0.0, -1.0);
    var l_s = luma_off(uv, rcp, 0.0, 1.0);
    let l_w = luma_off(uv, rcp, -1.0, 0.0);
    let l_e = luma_off(uv, rcp, 1.0, 0.0);
    let l_max = max(max(max(l_n, l_s), max(l_w, l_e)), l_m);
    let l_min = min(min(min(l_n, l_s), min(l_w, l_e)), l_m);
    let range = l_max - l_min;
    if (range < max(EDGE_THRESHOLD_MIN, l_max * EDGE_THRESHOLD)) {
        return centre;
    }

    let l_nw = luma_off(uv, rcp, -1.0, -1.0);
    let l_ne = luma_off(uv, rcp, 1.0, -1.0);
    let l_sw = luma_off(uv, rcp, -1.0, 1.0);
    let l_se = luma_off(uv, rcp, 1.0, 1.0);

    // Edge direction: second differences across rows against across columns.
    let l_ns = l_n + l_s;
    let l_we = l_w + l_e;
    let edge_h = abs(-2.0 * l_w + (l_nw + l_sw)) + abs(-2.0 * l_m + l_ns) * 2.0 + abs(-2.0 * l_e + (l_ne + l_se));
    let edge_v = abs(-2.0 * l_n + (l_nw + l_ne)) + abs(-2.0 * l_m + l_we) * 2.0 + abs(-2.0 * l_s + (l_sw + l_se));
    let horizontal = edge_h >= edge_v;

    // Sub-pixel aliasing amount: the 3x3 low-pass against the centre, relative to the contrast, smoothed.
    let average = (2.0 * (l_ns + l_we) + (l_nw + l_ne + l_sw + l_se)) / 12.0;
    let sub_c = clamp(abs(average - l_m) / range, 0.0, 1.0);
    let sub_f = (-2.0 * sub_c + 3.0) * sub_c * sub_c;
    let sub_h = sub_f * sub_f * SUBPIX;

    // The side of the edge with the steeper gradient.
    if (!horizontal) {
        l_n = l_w;
        l_s = l_e;
    }
    var step_len = select(rcp.x, rcp.y, horizontal);
    let grad_n = abs(l_n - l_m);
    let grad_s = abs(l_s - l_m);
    let pair_n = grad_n >= grad_s;
    let gradient = max(grad_n, grad_s);
    var l_pair = select(l_s, l_n, pair_n) + l_m;
    if (pair_n) {
        step_len = -step_len;
    }

    // Search along the edge, from half a pixel onto it, both ways until the pair's average luma changes enough.
    var pos_b = uv;
    var off = vec2<f32>(0.0, rcp.y);
    if (horizontal) {
        pos_b.y += step_len * 0.5;
        off = vec2<f32>(rcp.x, 0.0);
    } else {
        pos_b.x += step_len * 0.5;
    }
    let scaled = gradient * 0.25;
    let l_mm = l_m - l_pair * 0.5;
    var pos_n = pos_b - off * STEPS[0];
    var pos_p = pos_b + off * STEPS[0];
    var end_n = luma_at(pos_n) - l_pair * 0.5;
    var end_p = luma_at(pos_p) - l_pair * 0.5;
    var done_n = abs(end_n) >= scaled;
    var done_p = abs(end_p) >= scaled;
    for (var k = 1; k < STEP_COUNT; k++) {
        if (done_n && done_p) {
            break;
        }
        if (!done_n) {
            pos_n -= off * STEPS[k];
            end_n = luma_at(pos_n) - l_pair * 0.5;
            done_n = abs(end_n) >= scaled;
        }
        if (!done_p) {
            pos_p += off * STEPS[k];
            end_p = luma_at(pos_p) - l_pair * 0.5;
            done_p = abs(end_p) >= scaled;
        }
    }

    // How far to move toward the nearer end, if that end's luma crosses the right way; at least the sub-pixel amount.
    var dst_n = uv.y - pos_n.y;
    var dst_p = pos_p.y - uv.y;
    if (horizontal) {
        dst_n = uv.x - pos_n.x;
        dst_p = pos_p.x - uv.x;
    }
    let below = l_mm < 0.0;
    let good_n = (end_n < 0.0) != below;
    let good_p = (end_p < 0.0) != below;
    let near_n = dst_n < dst_p;
    let dst = min(dst_n, dst_p);
    let good = select(good_p, good_n, near_n);
    let offset = select(0.0, 0.5 - dst / (dst_n + dst_p), good);
    let amount = max(offset, sub_h);
    var at = uv;
    if (horizontal) {
        at.y += amount * step_len;
    } else {
        at.x += amount * step_len;
    }
    return vec4<f32>(textureSampleLevel(src, samp, at, 0.0).rgb, centre.a);
}
"#;

/// The FXAA pass (module documentation), installed in the chain's FXAA slot.
pub struct FxaaPass {
    handle: AaHandle,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    /// Bind groups by input view: the chain alternates two targets, so at most two are kept; a resize replaces them.
    groups: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
}

impl FxaaPass {
    /// The pass and the handle the renderer keeps on it, the option given.
    pub fn new(device: &wgpu::Device, option: &AaOption) -> (FxaaPass, AaHandle) {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fxaa shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("fxaa"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("fxaa"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("fxaa"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format: SCENE_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("fxaa"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let handle = AaHandle::new(option);
        (FxaaPass { handle: handle.clone(), layout, sampler, pipeline, groups: Vec::new() }, handle)
    }

    fn group(&mut self, device: &wgpu::Device, input: &wgpu::TextureView) -> usize {
        if let Some(i) = self.groups.iter().position(|(v, _)| v == input) {
            return i;
        }
        if self.groups.len() >= 2 {
            self.groups.clear();
        }
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("fxaa"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(input) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.groups.push((input.clone(), group));
        self.groups.len() - 1
    }
}

impl PostPass for FxaaPass {
    fn active(&mut self, _frame: &PostFrame<'_>) -> bool {
        self.handle.enabled()
    }

    fn encode(&mut self, frame: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, output: &wgpu::TextureView) {
        let _p = crate::profile::scope("post: fxaa");
        let g = self.group(frame.device, input);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("fxaa"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.groups[g].1, &[]);
        pass.draw(0..3, 0..1);
        self.handle.drawn.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests;
