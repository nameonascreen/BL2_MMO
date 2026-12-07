//! Owner: lane V5-BLOOM (BL2_MMO fork, visual parity plan). Bloom: the bloom part of the chain's
//! `UberPostProcessEffect` entry, drawn over the HDR scene image after the scene and before colour grading.
//!
//! AI-assisted (Claude Code). Written from the post chain's resolved settings ([`crate::post::chain::BloomSettings`],
//! read from the packages by lane V5-CHAIN), from UE3's public documentation of the bloom properties and of its bloom
//! implementation (named below), and from the wgpu 30 API; not from any listing or shader dump. No bl-sdk live read
//! and no REA decode were available to this lane. Decision: `docs/decisions/2026-12/2026-12-06-*-bloom-*`.
//!
//! **Inputs** (each frame, [`BloomParams::of`]): the chain's resolved settings and the Uber entry, through
//! [`BloomSettings::of`] (`bEnableBloom`, `Bloom_Scale`, `Bloom_Threshold`, `Bloom_Tint`,
//! `Bloom_ScreenBlendThreshold`, each the world or volume value where its `bOverride_` flag is set, else the Uber
//! entry's own property; the volume blend by `Bloom_InterpolationDuration` is the chain's). The kernel radius is
//! `DOF_BlurBloomKernelSize` taken the same way against the Uber entry's `BlurBloomKernelSize` ([`KERNEL_PAIR`]);
//! [`FALLBACK_KERNEL`] only when neither reads. The Uber entry's `SceneMultiplier` is not applied (it scales every
//! scene read of the whole Uber effect, colour grading's too; the census prints it).
//!
//! **The pass** (UE3's public bloom; every step UNVERIFIED for BL2, whose Uber shader is native and compiled into
//! its shader cache, not read):
//! 1. **Bright pass and downsample**: each pixel of a [`DOWNSAMPLE`]-times smaller target averages the 4x4 scene
//!    pixels it covers, each after the threshold: UE3's reference says a pixel contributes when *any component*
//!    (R, G, B) exceeds `BloomThreshold`, so the host keeps the part of the pixel above it by its largest component,
//!    hue kept: `c * max(m - T, 0) / m`, `m = max(r, g, b)` ([`bright`]). The threshold applies before averaging, so
//!    a sign a few pixels wide still blooms.
//!    **Value scale:** the threshold is compared with the HDR scene target's linear values as the scene pass wrote
//!    them: the host's exposure maps the brightest sun-plus-sky sum to 1 (`render.rs`, the lighting's exposure), so
//!    with Sanctuary's threshold of 1 a fully sunlit white diffuse surface sits at or under it, and what goes over
//!    is emissive light (lane V1-EMISSIVE), specular highlights (lane V1-SPEC) and baked light stacked on the sun. Bloom runs before colour grading and its tone-mapper scale (lane V5-GRADE,
//!    after this pass in the same Uber slot), as UE3 adds bloom "before tone mapping". Whether BL2's scene colour
//!    is on the same scale as the host's (that is, whether BL2's exposure also puts direct sunlight at 1) is not
//!    known: UNVERIFIED. The quarter resolution is UE3's published choice ("quarter resolution
//!    (1/16 the area)").
//! 2. **Separable blur**: a horizontal then a vertical Gaussian at the small resolution, for each of UE3's three
//!    Gaussians (small, medium, large) whose weight in the Uber entry ([`GAUSSIAN_PROPS`]) is not 0, the weighted
//!    results summed. The installed Uber entry sets the weights 0 / 1 / 0, UE3's documented single-Gaussian
//!    default, so one medium Gaussian is drawn. A Gaussian's radius is the kernel size (capped at [`MAX_KERNEL`])
//!    times its size scale, in pixels of a [`KERNEL_REFERENCE_WIDTH`]-wide view, scaled by the view's width (cap,
//!    reference width and width scaling are published for UE3's bloom), then divided by [`DOWNSAMPLE`]. UE3 draws
//!    the medium and large Gaussians at half and a quarter of the bloom resolution; the host draws all three at the
//!    bloom resolution, which changes cost, not shape. How the radius maps to the Gaussian's width is not published:
//!    the host uses `sigma = radius * SIGMA_PER_RADIUS` and truncates at the radius ([`gaussian`]), named and
//!    chosen, UNVERIFIED.
//! 3. **Scale, tint and screen blend**: the blurred bloom times `BloomScale` and `BloomTint` (RGB) is added to the
//!    full-resolution scene, bilinearly upsampled. `BloomScreenBlendThreshold` is documented as behaving "like
//!    Photoshop's screen blend mode", stopping bloom on pixels already brighter than it; the host takes Photoshop's
//!    screen `1 - (1 - a)(1 - b)` in units of the threshold `T`, which is `s + b (1 - s / T)`, with the scene's
//!    luminance for `s` and the factor clamped at 0 ([`screen_blend`]). Luminance weights [`LUMA`] (Rec. 709) are a
//!    host choice.
//!
//! With bloom disabled, a scale of 0 or no settings, the pass copies the image unchanged.
//!
//! **Census** ([`BloomHandle`]): a capture asks for one; the pass then also writes, per full-resolution pixel, the
//! scene's largest component and the largest component the bloom added, and the capture reads it back and counts.

use std::sync::{Arc, Mutex};

use crate::post::chain::{BloomSettings, ChainEffect, Field, PostFrame, PostPass, Resolved, SCENE_FORMAT, effective};

/// UE3's published bloom resolution: a quarter of the view on each axis.
pub const DOWNSAMPLE: u32 = 4;
/// UE3's published reference: the kernel size is in pixels of a view this wide, and scales with the view's width.
pub const KERNEL_REFERENCE_WIDTH: f32 = 1280.0;
/// UE3's published cap on the bloom kernel size.
pub const MAX_KERNEL: f32 = 64.0;
/// The settings field and the Uber property naming the bloom radius (pairing read from the names, UNVERIFIED).
pub const KERNEL_PAIR: (&str, &str) = ("DOF_BlurBloomKernelSize", "BlurBloomKernelSize");
/// Host choice, used only when neither [`KERNEL_PAIR`] value reads: UE3's documented default bloom kernel size.
/// UNVERIFIED for BL2.
pub const FALLBACK_KERNEL: f32 = 16.0;
/// The Uber entry's three Gaussians (UE3's published multi-Gaussian bloom: small, medium, large, each a weight and a
/// size scale of the kernel). The installed Uber entry declares all six.
pub const GAUSSIAN_PROPS: [(&str, &str); 3] = [
    ("BloomWeightSmall", "BloomSizeScaleSmall"),
    ("BloomWeightMedium", "BloomSizeScaleMedium"),
    ("BloomWeightLarge", "BloomSizeScaleLarge"),
];
/// Used only when the Uber entry's Gaussian properties do not read: UE3's documented default, one Gaussian
/// ("weights: 0/1/0") at the kernel size; the scales are the installed Uber entry's values (2026-12-06).
pub const FALLBACK_GAUSSIANS: [(f32, f32); 3] = [(0.0, 0.25), (1.0, 1.0), (0.0, 3.0)];
/// Host choice: the Gaussian's standard deviation as a fraction of the radius, so the radius is three standard
/// deviations (99.7% of the Gaussian's mass) and the edge tap weighs `exp(-4.5)` (1.1%) of the centre. A first try
/// at two standard deviations drew visibly square halos round the brightest bulbs on Sanctuary (scene values near
/// 50): the separable kernel's truncation showed. How BL2 sizes its kernel is not public; UNVERIFIED.
pub const SIGMA_PER_RADIUS: f32 = 1.0 / 3.0;
/// Host choice: the most taps on each side of the centre at the small resolution (a 64 kernel on a 3840-wide view
/// is 48), a shader loop bound.
pub const MAX_TAPS: u32 = 64;
/// Host choice: Rec. 709 luminance weights for the screen blend. UNVERIFIED for BL2.
pub const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
/// The census stats target: the scene's largest component and the bloom's added largest component.
const STATS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg32Float;
/// Bytes of the pass's uniform: five `vec4`s.
const PARAMS_BYTES: u64 = 80;

/// The bright pass of one pixel (module documentation, step 1).
pub fn bright(c: [f32; 3], threshold: f32) -> [f32; 3] {
    let m = c[0].max(c[1]).max(c[2]);
    if m <= 1e-6 {
        return [0.0; 3];
    }
    let k = (m - threshold).max(0.0) / m;
    c.map(|x| x.max(0.0) * k)
}

/// The screen blend of bloom `b` onto scene `s` (module documentation, step 3).
pub fn screen_blend(s: [f32; 3], b: [f32; 3], threshold: f32) -> [f32; 3] {
    let lum = s[0] * LUMA[0] + s[1] * LUMA[1] + s[2] * LUMA[2];
    let f = if threshold > 0.0 { (1.0 - lum / threshold).clamp(0.0, 1.0) } else { 0.0 };
    [s[0] + b[0] * f, s[1] + b[1] * f, s[2] + b[2] * f]
}

/// The blur radius in small-target pixels for a view `width` pixels wide, kernel size `kernel` and a Gaussian's size
/// scale `scale`, and its sigma. The published cap applies to the kernel size, before the scale (so the large
/// Gaussian stays larger); the radius is then bounded by [`MAX_TAPS`]. UNVERIFIED.
pub fn gaussian(kernel: f32, scale: f32, width: u32) -> (f32, f32) {
    let full = kernel.clamp(0.0, MAX_KERNEL) * scale.max(0.0) * width as f32 / KERNEL_REFERENCE_WIDTH;
    let radius = (full / DOWNSAMPLE as f32).min(MAX_TAPS as f32);
    (radius, radius * SIGMA_PER_RADIUS)
}

/// The size of the small targets for a `size` view.
pub fn small_size(size: (u32, u32)) -> (u32, u32) {
    (size.0.div_ceil(DOWNSAMPLE).max(1), size.1.div_ceil(DOWNSAMPLE).max(1))
}

/// The values a frame's bloom draws with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BloomParams {
    pub settings: BloomSettings,
    /// The kernel size (pixels at [`KERNEL_REFERENCE_WIDTH`]) and whether it was read.
    pub kernel: f32,
    pub kernel_read: bool,
    /// The Uber entry's `SceneMultiplier`, reported, not applied.
    pub scene_multiplier: Option<f32>,
    /// The three Gaussians' (weight, size scale) ([`GAUSSIAN_PROPS`]) and whether they were read.
    pub gaussians: [(f32, f32); 3],
    pub gaussians_read: bool,
}

impl BloomParams {
    /// From the chain's resolved settings and its Uber entry. `None` when the bloom values do not read.
    pub fn of(resolved: &Resolved, uber: Option<&ChainEffect>) -> Option<BloomParams> {
        let settings = BloomSettings::of(&resolved.settings, uber)?;
        let kernel = match effective(&resolved.settings, KERNEL_PAIR.0, uber, KERNEL_PAIR.1) {
            Some(Field::Float(k)) => Some(k),
            _ => None,
        };
        let own = |name: &str| {
            uber.and_then(|e| {
                e.values.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, f)| match f {
                    Field::Float(x) => Some(*x),
                    _ => None,
                })
            })
        };
        let scene_multiplier = own("SceneMultiplier");
        let read: Option<Vec<(f32, f32)>> = GAUSSIAN_PROPS.iter().map(|(w, sc)| Some((own(w)?, own(sc)?))).collect();
        let gaussians_read = read.is_some();
        let gaussians = match read {
            Some(g) => [g[0], g[1], g[2]],
            None => FALLBACK_GAUSSIANS,
        };
        Some(BloomParams {
            settings,
            kernel: kernel.unwrap_or(FALLBACK_KERNEL),
            kernel_read: kernel.is_some(),
            scene_multiplier,
            gaussians,
            gaussians_read,
        })
    }

    /// Whether anything is added.
    pub fn draws(&self) -> bool {
        self.settings.enabled
            && self.settings.scale > 0.0
            && self.settings.tint[..3].iter().any(|t| *t > 0.0)
            && self.gaussians.iter().any(|(w, _)| *w > 0.0)
    }

    pub fn line(&self, width: u32) -> String {
        let s = &self.settings;
        let blurs: Vec<String> = self
            .gaussians
            .iter()
            .zip(["small", "medium", "large"])
            .filter(|((w, _), _)| *w > 0.0)
            .map(|((w, sc), name)| {
                let (r, sg) = gaussian(self.kernel, *sc, width);
                format!("{name} weight {w} radius {r:.2} sigma {sg:.2}")
            })
            .collect();
        format!(
            "bEnableBloom {}, scale {}, threshold {} (against the HDR scene's linear values, before grading), tint [{:.3}, {:.3}, {:.3}, {:.3}], screen blend threshold {}, kernel {}{}; Gaussians{} at 1/{DOWNSAMPLE} resolution: {}; SceneMultiplier {} (not applied)",
            s.enabled,
            s.scale,
            s.threshold,
            s.tint[0],
            s.tint[1],
            s.tint[2],
            s.tint[3],
            s.screen_blend_threshold,
            self.kernel,
            if self.kernel_read { "" } else { " (fallback, not read)" },
            if self.gaussians_read { "" } else { " (fallback, not read)" },
            if blurs.is_empty() { "none".to_string() } else { blurs.join(", ") },
            self.scene_multiplier.map_or("unread".into(), |m| m.to_string()),
        )
    }
}

/// One view's census (module documentation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BloomCensus {
    pub params: Option<BloomParams>,
    pub pixels: u64,
    /// Pixels whose largest component is above 1, and above the threshold.
    pub above_one: u64,
    pub above_threshold: u64,
    /// Pixels the bloom raised by at least one 8-bit step (1/255 linear) in some component.
    pub receiving: u64,
    /// The largest scene component, and the largest added.
    pub peak: f32,
    pub peak_added: f32,
}

impl BloomCensus {
    pub fn line(&self, width: u32) -> String {
        let pct = |n: u64| if self.pixels == 0 { 0.0 } else { 100.0 * n as f64 / self.pixels as f64 };
        format!(
            "{}; of {} pixels: {} above 1 ({:.3}%), {} above the threshold ({:.3}%), {} raised by bloom >= 1/255 ({:.2}%); peak scene component {:.2}, peak added {:.3}",
            self.params.map_or("bloom values not read: passes through".into(), |p| p.line(width)),
            self.pixels,
            self.above_one,
            pct(self.above_one),
            self.above_threshold,
            pct(self.above_threshold),
            self.receiving,
            pct(self.receiving),
            self.peak,
            self.peak_added
        )
    }
}

/// What the capture shares with the pass: the census request and the last frame's readback.
#[derive(Default)]
struct Shared {
    census: bool,
    params: Option<BloomParams>,
    /// The stats readback buffer, its padded row bytes and the frame size.
    readback: Option<(wgpu::Buffer, u32, (u32, u32))>,
}

/// The capture's handle on the installed pass.
#[derive(Clone, Default)]
pub struct BloomHandle(Arc<Mutex<Shared>>);

impl BloomHandle {
    /// Asks the pass to write its census stats on every frame from now on.
    pub fn request_census(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.census = true;
        }
    }

    /// Reads back the census of the last frame encoded and submitted. `None` when none was asked for or drawn.
    pub fn read(&self, device: &wgpu::Device) -> Result<Option<BloomCensus>, String> {
        let s = self.0.lock().map_err(|_| "the bloom state lock is poisoned")?;
        let Some((buffer, padded, (width, height))) = &s.readback else { return Ok(None) };
        let slice = buffer.slice(..);
        let mapped = Arc::new(Mutex::new(None));
        let done = Arc::clone(&mapped);
        slice.map_async(wgpu::MapMode::Read, move |r| {
            if let Ok(mut slot) = done.lock() {
                *slot = Some(r);
            }
        });
        device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        match mapped.lock().map_err(|_| "the bloom readback callback panicked")?.take() {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(e.to_string()),
            None => return Err("the bloom readback was not mapped".into()),
        }
        let threshold = s.params.map(|p| p.settings.threshold);
        let mut c = BloomCensus { params: s.params, ..BloomCensus::default() };
        {
            let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
            for y in 0..*height as usize {
                let row = &data[y * *padded as usize..][..*width as usize * 8];
                for px in row.chunks_exact(8) {
                    let scene = f32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                    let added = f32::from_le_bytes([px[4], px[5], px[6], px[7]]);
                    c.pixels += 1;
                    c.above_one += u64::from(scene > 1.0);
                    c.above_threshold += u64::from(threshold.is_some_and(|t| scene > t));
                    c.receiving += u64::from(added >= 1.0 / 255.0);
                    c.peak = c.peak.max(scene);
                    c.peak_added = c.peak_added.max(added);
                }
            }
        }
        buffer.unmap();
        Ok(Some(c))
    }
}

const SHADER: &str = r#"
struct Params {
    // threshold, scale, screen blend threshold, radius (small pixels)
    a: vec4<f32>,
    tint: vec4<f32>,
    // direction x, y; sigma; draws (1 or 0)
    b: vec4<f32>,
    // full width, height; small width, height
    size: vec4<f32>,
    // the Gaussian's weight (vertical pass)
    c: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var bloom_tex: texture_2d<f32>;

const LUMA: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
const DOWNSAMPLE: i32 = 4;
const MAX_TAPS: i32 = 64;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}

fn bright(c: vec3<f32>) -> vec3<f32> {
    let m = max(c.r, max(c.g, c.b));
    if (m <= 1e-6) {
        return vec3<f32>(0.0);
    }
    return max(c, vec3<f32>(0.0)) * (max(m - p.a.x, 0.0) / m);
}

// Step 1: the small target's pixel averages the bright pass of the scene pixels it covers.
@fragment
fn fs_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<i32>(p.size.xy);
    let base = vec2<i32>(pos.xy) * DOWNSAMPLE;
    var sum = vec3<f32>(0.0);
    for (var j = 0; j < DOWNSAMPLE; j++) {
        for (var i = 0; i < DOWNSAMPLE; i++) {
            let c = clamp(base + vec2<i32>(i, j), vec2<i32>(0), full - vec2<i32>(1));
            sum += bright(textureLoad(src, c, 0).rgb);
        }
    }
    return vec4<f32>(sum / f32(DOWNSAMPLE * DOWNSAMPLE), 1.0);
}

// Step 2: one direction of the separable Gaussian, at the small resolution.
fn blur(pos: vec4<f32>) -> vec3<f32> {
    let small = vec2<i32>(p.size.zw);
    let here = vec2<i32>(pos.xy);
    let dir = vec2<i32>(p.b.xy);
    let taps = min(i32(ceil(p.a.w)), MAX_TAPS);
    let sigma = max(p.b.z, 1e-3);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var k = -taps; k <= taps; k++) {
        let x = f32(k);
        if (abs(x) > p.a.w + 1e-4 && k != 0) {
            continue;
        }
        let w = exp(-(x * x) / (2.0 * sigma * sigma));
        let c = clamp(here + dir * k, vec2<i32>(0), small - vec2<i32>(1));
        sum += textureLoad(src, c, 0).rgb * w;
        weight += w;
    }
    return sum / weight;
}

@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(blur(pos), 1.0);
}

// Step 2, vertical: the same, times the Gaussian's weight, added into the sum of the Gaussians.
@fragment
fn fs_blur_add(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(blur(pos) * p.c.x, 1.0);
}

fn added(s: vec3<f32>, pos: vec2<f32>) -> vec3<f32> {
    if (p.b.w < 0.5) {
        return vec3<f32>(0.0);
    }
    let uv = pos / (p.size.zw * f32(DOWNSAMPLE));
    let b = textureSampleLevel(bloom_tex, samp, uv, 0.0).rgb * p.a.y * p.tint.rgb;
    let t = p.a.z;
    var f = 0.0;
    if (t > 0.0) {
        f = clamp(1.0 - dot(s, LUMA) / t, 0.0, 1.0);
    }
    return b * f;
}

// Step 3: scaled, tinted and screen-blended onto the scene.
@fragment
fn fs_composite(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(pos.xy), 0);
    return vec4<f32>(s.rgb + added(s.rgb, pos.xy), s.a);
}

// The census: the scene's largest component and the largest component added.
@fragment
fn fs_stats(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let s = textureLoad(src, vec2<i32>(pos.xy), 0).rgb;
    let a = added(s, pos.xy);
    return vec4<f32>(max(s.r, max(s.g, s.b)), max(a.r, max(a.g, a.b)), 0.0, 1.0);
}
"#;

/// The small targets for one frame size: the bright pass, the horizontal blur, the sum of the Gaussians.
struct Small {
    size: (u32, u32),
    views: [wgpu::TextureView; 3],
}

/// The bloom pass (module documentation), installed in the chain's Uber slot.
pub struct BloomPass {
    uber: Option<ChainEffect>,
    shared: BloomHandle,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    bright: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    blur_add: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    stats: wgpu::RenderPipeline,
    /// Uniforms: the bright, composite and stats passes', then each Gaussian's horizontal and vertical.
    params: [wgpu::Buffer; 7],
    small: Option<Small>,
    /// The census target and readback buffer, with their size.
    stats_target: Option<(wgpu::Texture, wgpu::Buffer, u32, (u32, u32))>,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn small_target(device: &wgpu::Device, size: (u32, u32)) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("bloom small"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// The uniform bytes (shader `Params`) for Gaussian `k` (0..3) in direction `dir`; `k` is ignored with a zero
/// direction (the bright, composite and stats passes).
fn params_bytes(p: Option<&BloomParams>, k: usize, dir: [f32; 2], size: (u32, u32)) -> Vec<u8> {
    let small = small_size(size);
    let (radius, sigma, weight, draws, s) = match p {
        Some(p) => {
            let (w, sc) = p.gaussians[k];
            let (r, sg) = gaussian(p.kernel, sc, size.0);
            (r, sg, w, p.draws(), p.settings)
        }
        None => (0.0, 0.0, 0.0, false, BloomSettings { enabled: false, scale: 0.0, threshold: 1.0, tint: [0.0; 4], screen_blend_threshold: 0.0 }),
    };
    let floats = [
        s.threshold,
        s.scale,
        s.screen_blend_threshold,
        radius,
        s.tint[0],
        s.tint[1],
        s.tint[2],
        s.tint[3],
        dir[0],
        dir[1],
        sigma,
        if draws { 1.0 } else { 0.0 },
        size.0 as f32,
        size.1 as f32,
        small.0 as f32,
        small.1 as f32,
        weight,
        0.0,
        0.0,
        0.0,
    ];
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

impl BloomPass {
    /// The pass, drawing with the chain's Uber entry `uber` (`PostChain::effect(EntryKind::Uber)`), and the handle the
    /// capture asks for its census through.
    pub fn new(device: &wgpu::Device, uber: Option<ChainEffect>) -> (BloomPass, BloomHandle) {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bloom shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bloom"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture_entry(3),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("bloom"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str, format: wgpu::TextureFormat, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("bloom"),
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
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("bloom upsample"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let buffer = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bloom params"),
                size: PARAMS_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let add = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let shared = BloomHandle::default();
        let pass = BloomPass {
            uber,
            shared: shared.clone(),
            bright: pipeline("fs_bright", SCENE_FORMAT, None),
            blur: pipeline("fs_blur", SCENE_FORMAT, None),
            blur_add: pipeline(
                "fs_blur_add",
                SCENE_FORMAT,
                Some(wgpu::BlendState { color: add, alpha: add }),
            ),
            composite: pipeline("fs_composite", SCENE_FORMAT, None),
            stats: pipeline("fs_stats", STATS_FORMAT, None),
            layout,
            sampler,
            params: std::array::from_fn(|_| buffer()),
            small: None,
            stats_target: None,
        };
        (pass, shared)
    }

    fn group(&self, device: &wgpu::Device, src: &wgpu::TextureView, params: usize, bloom: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("bloom"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.params[params].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(bloom) },
            ],
        })
    }
}

fn draw(encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, target: &wgpu::TextureView) {
    draw_load(encoder, pipeline, group, target, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
}

fn draw_load(
    encoder: &mut wgpu::CommandEncoder,
    pipeline: &wgpu::RenderPipeline,
    group: &wgpu::BindGroup,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("bloom"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

impl PostPass for BloomPass {
    fn encode(&mut self, frame: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, output: &wgpu::TextureView) {
        let (device, size) = (frame.device, frame.size);
        let params = BloomParams::of(frame.settings, self.uber.as_ref());
        frame.queue.write_buffer(&self.params[0], 0, &params_bytes(params.as_ref(), 0, [0.0, 0.0], size));
        for k in 0..3 {
            frame.queue.write_buffer(&self.params[1 + 2 * k], 0, &params_bytes(params.as_ref(), k, [1.0, 0.0], size));
            frame.queue.write_buffer(&self.params[2 + 2 * k], 0, &params_bytes(params.as_ref(), k, [0.0, 1.0], size));
        }
        let small = small_size(size);
        if self.small.as_ref().is_none_or(|s| s.size != small) {
            self.small = Some(Small {
                size: small,
                views: std::array::from_fn(|_| small_target(device, small)),
            });
        }
        let Some(s) = &self.small else { return };
        let [a, b, sum] = &s.views;
        if let Some(p) = params.filter(BloomParams::draws) {
            draw(encoder, &self.bright, &self.group(device, input, 0, b), a);
            let mut first = true;
            for (k, (w, _)) in p.gaussians.iter().enumerate() {
                if *w <= 0.0 {
                    continue;
                }
                draw(encoder, &self.blur, &self.group(device, a, 1 + 2 * k, a), b);
                let load = if first { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load };
                draw_load(encoder, &self.blur_add, &self.group(device, b, 2 + 2 * k, b), sum, load);
                first = false;
            }
        }
        let composite = self.group(device, input, 0, sum);
        draw(encoder, &self.composite, &composite, output);

        let Ok(mut shared) = self.shared.0.lock() else { return };
        shared.params = params;
        if !shared.census {
            return;
        }
        if self.stats_target.as_ref().is_none_or(|t| t.3 != size) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("bloom census"),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: STATS_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let padded = (size.0 * 8).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("bloom census readback"),
                size: u64::from(padded) * u64::from(size.1),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            self.stats_target = Some((texture, buffer, padded, size));
        }
        let Some((texture, buffer, padded, _)) = &self.stats_target else { return };
        draw(encoder, &self.stats, &composite, &texture.create_view(&Default::default()));
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(*padded), rows_per_image: Some(size.1) },
            },
            wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        );
        shared.readback = Some((buffer.clone(), *padded, size));
    }
}

#[cfg(test)]
mod tests;
