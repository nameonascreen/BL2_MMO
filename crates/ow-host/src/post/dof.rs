//! Owner: lane V5-DOF (BL2_MMO fork, visual parity plan). Depth of field (the depth-of-field part of the chain's
//! `UberPostProcessEffect` entry) and ambient occlusion (the chain's `AmbientOcclusionEffect` entry), each drawn only
//! where the packages' settings and the game's own system settings ask for it.
//!
//! AI-assisted (Claude Code). Written from the post chain's resolved settings and entries (read from the packages by
//! lane V5-CHAIN), from UE3's public post-process reference (the property descriptions quoted below), from the names
//! the installed script uses (read locally, names only), and from the wgpu 30 API; not from any listing or shader
//! dump. No bl-sdk live read and no REA decode were available to this lane (neither is installed on the lane's
//! machine). Decision: `docs/decisions/2026-12/2026-12-06-*-depth-of-field-and-ambient-occlusion*`.
//!
//! **The switches** ([`SystemSettings`]): the installed script's video options name two `[SystemSettings]` keys,
//! `DepthOfField` and `AmbientOcclusion`, which the player turns on and off. A switch set to false turns its effect
//! off; an unset one leaves the decision to the packages. The host does not read the game's or the player's config
//! files: the project's config-reader census (`ow-cli`'s `after_login_census`) keeps every crate from naming them
//! until a maintainer ruling allows a reader, as the one for the shipped default-game file did (decision
//! 2026-11-19-148). So both switches are unset here and the census says so; the shipped engine defaults were recorded
//! with ambient occlusion on (`docs/BL2_REMASTER_ANALYSIS.md`), which agrees with the packages deciding.
//!
//! **Depth of field** ([`DofParams`], [`DofPass`], in the Uber slot before bloom):
//! - Values: `bEnableDOF` of the resolved settings; then each of [`DOF_PAIRS`] the way the chain's other Uber
//!   values are taken ([`effective`]: the settings value where its `bOverride_` flag is set and the Uber entry takes
//!   the world settings, else the entry's own property). Where the entry's `bOverrideDOFSettings` is true, its
//!   `*Override` properties ([`OVERRIDE_PROPS`]) replace those values: the installed script sets that flag and
//!   `FocusDistanceOverride` on the entry for its third-person menus; nothing in the host sets it yet, so it is false
//!   as loaded. UNVERIFIED.
//! - The amount: UE3's reference says the focus centre "is always in focus and the focus amount falls off to full
//!   blurryness at the edge of the focus radius depending on the FalloffExponent", with upper limits for objects in
//!   front of and behind the focus plane and a minimum. So the host's unfocused fraction at view depth `z` is
//!   `clamp((|z - F| / R) ^ E, Min, z < F ? MaxNear : MaxFar)` with the ratio capped at 1 ([`DofParams::unfocus`]).
//!   `F` is `FocusDistance` (`FOCUS_Distance`) or the distance from the eye to `FocusPosition` (`FOCUS_Position`).
//!   The scene depth's view depth is `near / depth` (reverse-Z, infinite; depth 0, the empty sky, is infinitely
//!   far). Where the caller drew the first-person view model, its own depth gives the depth there, so the gun is
//!   seen near (UE3 draws it in the foreground group; whether BL2's depth of field then sees it near is
//!   UNVERIFIED).
//! - The blur (UE3's `DOFType_SimpleDOF`, the entry's type, at its `DOFQuality_Low`): a quarter-resolution image of
//!   the scene premultiplied by each pixel's unfocused fraction (so sharp pixels do not bleed into blurred ones), a
//!   separable Gaussian of radius `BlurKernelSize` (pixels of a [`KERNEL_REFERENCE_WIDTH`]-wide view, capped at
//!   [`MAX_KERNEL`], scaled by the view's width, then divided by [`DOWNSAMPLE`]; the conventions lane V5-BLOOM
//!   uses, published for UE3's shared DOF-and-bloom blur), then each pixel mixed from sharp toward the blurred image
//!   by its unfocused fraction. The mix, the premultiplication and `sigma = radius / 3` are host choices;
//!   UNVERIFIED.
//!
//! **Ambient occlusion** ([`AoParams`], [`AoPass`], in the AO slot; its `SceneDPG` is `SDPG_World`, so it runs after
//! the world group and before the view model, [`crate::post::chain::Stage::AfterWorld`]):
//! - Drawn when the entry is shown in game (`bShowInGame`), the resolved settings' `bAllowAmbientOcclusion` is not
//!   false, the `AmbientOcclusion` system setting is not false, and its radius and scale are above 0. The entry
//!   does not take the world settings (`bUseWorldSettings` false as installed); its own properties are used.
//! - Per pixel, from the scene depth only (UE3's AO reads depth): the position and a normal from the depth's
//!   neighbours; [`samples`] points in the hemisphere of radius `OcclusionRadius` around it, rotated by a fixed
//!   4x4 pattern (deterministic captures); a sample is occluded where the scene is in front of it. One in front by
//!   more than `HaloDistanceThreshold + HaloDistanceScale * z` is a halo and occludes `1 / (1 + HaloOcclusion * d^2)`
//!   (UE3's reference: "0 would result in full occlusion for that sample, increasing values map to quadratically
//!   decreasing occlusion values"; the exact curve is a host reading). `OcclusionAttenuation` weighs a sample by
//!   `1 / (1 + A * distance)` (0 as installed: equal weights).
//! - The occlusion `o` (weighted fraction) becomes `saturate(OcclusionScale * o ^ OcclusionPower - OcclusionBias)`,
//!   the visibility `max(1 - that, MinOcclusion)` ("minimum occlusion value after all other transforms ... keep dark
//!   areas from getting too dark"), faded to 1 from `OcclusionFadeoutMinDistance` to `OcclusionFadeoutMaxDistance`,
//!   and the scene colour moves toward `OcclusionColor` ("the color that will replace scene color where there is a
//!   lot of occlusion") by `1 - visibility` ([`ao_visibility`]). The order of power, scale and bias, the sample
//!   pattern and count, and the normal are host readings of the reference; UNVERIFIED.
//! - `OcclusionQuality` is `AO_High` as installed ("does not downsample"): full resolution. `FilterSize` is 0 and
//!   both history times 0 as installed: no blur filter and no history. The census names any of these (and `SSAO2`,
//!   `bAngleBasedSSAO`) that a map sets otherwise, since the host draws neither the downsampled qualities, the
//!   filter, the history nor those variants.
//!
//! **Cost**: an effect that does not draw is skipped by the chain ([`PostPass::active`]): no pass, no target swap.
//! Bind groups are cached by the views they bind; uniforms are written from stack arrays.
//!
//! **Census** ([`DofHandle`]): a capture asks for one; each pass then also writes its per-pixel amount (the unfocused
//! fraction, the occlusion `1 - visibility`) to a stats target that the capture reads back and counts.

use std::sync::{Arc, Mutex};

use crate::frame::Mat4;
use crate::post::bloom::{DOWNSAMPLE, KERNEL_REFERENCE_WIDTH, MAX_KERNEL, MAX_TAPS, SIGMA_PER_RADIUS};
use crate::post::chain::{ChainEffect, Field, PostFrame, PostPass, Resolved, SCENE_FORMAT, Settings, effective};

// ---------------------------------------------------------------------------------------------- system settings

/// The section that holds the switches.
pub const SECTION: &str = "SystemSettings";
/// The keys (named by the installed script's video options).
pub const KEY_DOF: &str = "DepthOfField";
pub const KEY_AO: &str = "AmbientOcclusion";

/// The two switches (`None`: not set; module documentation, "The switches").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SystemSettings {
    pub depth_of_field: Option<bool>,
    pub ambient_occlusion: Option<bool>,
}

impl SystemSettings {
    pub fn dof(&self) -> Option<bool> {
        self.depth_of_field
    }

    pub fn ao(&self) -> Option<bool> {
        self.ambient_occlusion
    }

    /// One census line.
    pub fn line(&self) -> String {
        let key = |k: &str, v: Option<bool>| match v {
            Some(b) => format!("{k}={b}"),
            None => format!("{k} not set, the packages decide"),
        };
        format!(
            "system settings [{SECTION}]: {}; {}; the game's config files are not read (no reader is allowed yet)",
            key(KEY_DOF, self.depth_of_field),
            key(KEY_AO, self.ambient_occlusion)
        )
    }
}

// ---------------------------------------------------------------------------------------------- depth of field

/// Settings fields and the Uber entry's properties they pair with, by name (census of 2026-12-06; pairing read from
/// the names, UNVERIFIED).
pub const DOF_PAIRS: [(&str, &str); 9] = [
    ("DOF_FalloffExponent", "FalloffExponent"),
    ("DOF_BlurKernelSize", "BlurKernelSize"),
    ("DOF_MaxNearBlurAmount", "MaxNearBlurAmount"),
    ("DOF_MinBlurAmount", "MinBlurAmount"),
    ("DOF_MaxFarBlurAmount", "MaxFarBlurAmount"),
    ("DOF_FocusType", "FocusType"),
    ("DOF_FocusInnerRadius", "FocusInnerRadius"),
    ("DOF_FocusDistance", "FocusDistance"),
    ("DOF_FocusPosition", "FocusPosition"),
];
/// The Uber entry's run-time overrides, in [`DOF_PAIRS`] order where one exists (`None`: no override property).
pub const OVERRIDE_PROPS: [Option<&str>; 9] = [
    Some("FalloffExponentOverride"),
    Some("BlurKernelSizeOverride"),
    Some("MaxNearBlurAmountOverride"),
    Some("MinBlurAmountOverride"),
    Some("MaxFarBlurAmountOverride"),
    None,
    Some("FocusInnerRadiusOverride"),
    Some("FocusDistanceOverride"),
    None,
];
/// The focus type that takes a world position.
pub const FOCUS_POSITION: &str = "FOCUS_Position";

/// The values a frame's depth of field draws with.
#[derive(Debug, Clone, PartialEq)]
pub struct DofParams {
    /// `bEnableDOF` of the resolved settings.
    pub enabled: bool,
    /// The `DepthOfField` system setting, where read.
    pub system: Option<bool>,
    pub falloff: f32,
    pub kernel: f32,
    pub max_near: f32,
    pub min: f32,
    pub max_far: f32,
    pub focus_type: String,
    pub inner_radius: f32,
    pub focus_distance: f32,
    pub focus_position: [f32; 3],
    /// The Uber entry's `bOverrideDOFSettings` replaced the values.
    pub overridden: bool,
}

fn float_of(f: Option<Field>) -> Option<f32> {
    match f? {
        Field::Float(x) => Some(x),
        Field::Int(i) => Some(i as f32),
        _ => None,
    }
}

fn own(effect: Option<&ChainEffect>, name: &str) -> Option<Field> {
    effect.and_then(|e| e.values.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, f)| f.clone()))
}

impl DofParams {
    /// From the chain's resolved settings, its Uber entry and the system setting. `None` when a value does not read.
    pub fn of(resolved: &Resolved, uber: Option<&ChainEffect>, system: Option<bool>) -> Option<DofParams> {
        let s: &Settings = &resolved.settings;
        let get = |i: usize| effective(s, DOF_PAIRS[i].0, uber, DOF_PAIRS[i].1);
        let overridden = matches!(own(uber, "bOverrideDOFSettings"), Some(Field::Bool(true)));
        let float = |i: usize| -> Option<f32> {
            if overridden && let Some(name) = OVERRIDE_PROPS[i] {
                return float_of(own(uber, name));
            }
            float_of(get(i))
        };
        let focus_type = match get(5)? {
            Field::Byte(_, Some(n)) => n,
            Field::Byte(b, None) => b.to_string(),
            _ => return None,
        };
        let focus_position = match get(8)? {
            Field::Struct(p) => [p.float("X")?, p.float("Y")?, p.float("Z")?],
            _ => return None,
        };
        Some(DofParams {
            enabled: s.bool("bEnableDOF").unwrap_or(false),
            system,
            falloff: float(0)?,
            kernel: float(1)?,
            max_near: float(2)?,
            min: float(3)?,
            max_far: float(4)?,
            focus_type,
            inner_radius: float(6)?,
            focus_distance: float(7)?,
            focus_position,
            overridden,
        })
    }

    /// Whether anything is blurred: enabled in the settings and not off in the system settings, a kernel, and some
    /// amount above 0.
    pub fn draws(&self) -> bool {
        self.enabled
            && self.system != Some(false)
            && self.kernel > 0.0
            && (self.max_near > 0.0 || self.max_far > 0.0 || self.min > 0.0)
    }

    /// The focus distance seen from `eye` (uu).
    pub fn focus(&self, eye: [f32; 3]) -> f32 {
        if self.focus_type.eq_ignore_ascii_case(FOCUS_POSITION) {
            let d = [0, 1, 2].map(|i| self.focus_position[i] - eye[i]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
        } else {
            self.focus_distance
        }
    }

    /// The unfocused fraction at view depth `z` with focus distance `focus` (module documentation).
    pub fn unfocus(&self, z: f32, focus: f32) -> f32 {
        unfocus(z, focus, self.inner_radius, self.falloff, self.min, self.max_near, self.max_far)
    }

    pub fn line(&self, width: u32, eye: [f32; 3]) -> String {
        let (r, sg) = dof_radius(self.kernel, width);
        format!(
            "bEnableDOF {}, system DepthOfField {}, {}; focus {} at {:.0} uu, inner radius {}, falloff exponent {}, \
             near max {}, far max {}, min {}; kernel {} (radius {r:.2} sigma {sg:.2} at 1/{DOWNSAMPLE} resolution); {}",
            self.enabled,
            self.system.map_or("unread".into(), |b| b.to_string()),
            if self.overridden { "bOverrideDOFSettings: the Uber entry's overrides" } else { "settings values" },
            self.focus_type,
            self.focus(eye),
            self.inner_radius,
            self.falloff,
            self.max_near,
            self.max_far,
            self.min,
            self.kernel,
            if self.draws() { "draws" } else { "does not draw (skipped)" },
        )
    }
}

/// `clamp((|z - focus| / radius) ^ exponent, min, z < focus ? max_near : max_far)`, the ratio capped at 1; a radius of
/// 0 or less puts everything off the focus plane at the cap.
pub fn unfocus(z: f32, focus: f32, radius: f32, exponent: f32, min: f32, max_near: f32, max_far: f32) -> f32 {
    let rel = z - focus;
    let cap = if rel < 0.0 { max_near } else { max_far };
    let ratio = if radius > 0.0 { (rel.abs() / radius).min(1.0) } else if rel == 0.0 { 0.0 } else { 1.0 };
    ratio.powf(exponent.max(0.0)).max(min).min(cap).max(0.0)
}

/// The blur radius and sigma in quarter-resolution pixels for kernel size `kernel` on a view `width` wide.
pub fn dof_radius(kernel: f32, width: u32) -> (f32, f32) {
    let full = kernel.clamp(0.0, MAX_KERNEL) * width as f32 / KERNEL_REFERENCE_WIDTH;
    let radius = (full / DOWNSAMPLE as f32).min(MAX_TAPS as f32);
    (radius, radius * SIGMA_PER_RADIUS)
}

// ---------------------------------------------------------------------------------------------- ambient occlusion

/// The values a frame's ambient occlusion draws with.
#[derive(Debug, Clone, PartialEq)]
pub struct AoParams {
    pub show_in_game: bool,
    /// `bAllowAmbientOcclusion` of the resolved settings (true when the struct does not declare it).
    pub allowed: bool,
    pub system: Option<bool>,
    pub color: [f32; 3],
    pub power: f32,
    pub scale: f32,
    pub bias: f32,
    pub min: f32,
    pub radius: f32,
    pub attenuation: f32,
    pub quality: String,
    pub fade_min: f32,
    pub fade_max: f32,
    pub halo_threshold: f32,
    pub halo_scale: f32,
    pub halo_occlusion: f32,
    /// Read and reported; what the host does not draw ([`AoParams::not_drawn`]).
    pub filter_size: f32,
    pub history: [f32; 2],
    pub ssao2: bool,
    pub angle_based: bool,
}

/// The quality the host draws as the reference describes it.
pub const AO_FULL_QUALITY: &str = "AO_High";

/// Host choice: hemisphere samples per pixel at `quality` (16 at `AO_High`; 8 otherwise, which no installed map
/// sets). UNVERIFIED.
pub fn samples(quality: &str) -> u32 {
    if quality.eq_ignore_ascii_case(AO_FULL_QUALITY) { 16 } else { 8 }
}

impl AoParams {
    /// From the chain's AO entry, the resolved settings and the system setting. `None` when a value does not read.
    pub fn of(entry: &ChainEffect, resolved: &Resolved, system: Option<bool>) -> Option<AoParams> {
        let e = Some(entry);
        let f = |n: &str| float_of(own(e, n));
        let b = |n: &str| match own(e, n) {
            Some(Field::Bool(x)) => Some(x),
            _ => None,
        };
        let color = match own(e, "OcclusionColor")? {
            Field::Struct(c) => {
                let part = |p: &str| match c.get(p)? {
                    Field::Float(x) => Some(*x),
                    Field::Byte(x, _) => Some(f32::from(*x) / 255.0),
                    _ => None,
                };
                [part("R")?, part("G")?, part("B")?]
            }
            _ => return None,
        };
        let quality = match own(e, "OcclusionQuality")? {
            Field::Byte(_, Some(n)) => n,
            Field::Byte(x, None) => x.to_string(),
            _ => return None,
        };
        Some(AoParams {
            show_in_game: entry.show_in_game != Some(false),
            allowed: resolved.settings.bool("bAllowAmbientOcclusion").unwrap_or(true),
            system,
            color,
            power: f("OcclusionPower")?,
            scale: f("OcclusionScale")?,
            bias: f("OcclusionBias")?,
            min: f("MinOcclusion")?,
            radius: f("OcclusionRadius")?,
            attenuation: f("OcclusionAttenuation").unwrap_or(0.0),
            quality,
            fade_min: f("OcclusionFadeoutMinDistance")?,
            fade_max: f("OcclusionFadeoutMaxDistance")?,
            halo_threshold: f("HaloDistanceThreshold")?,
            halo_scale: f("HaloDistanceScale")?,
            halo_occlusion: f("HaloOcclusion")?,
            filter_size: f("FilterSize").unwrap_or(0.0),
            history: [f("HistoryConvergenceTime").unwrap_or(0.0), f("HistoryWeightConvergenceTime").unwrap_or(0.0)],
            ssao2: b("SSAO2").unwrap_or(false),
            angle_based: b("bAngleBasedSSAO").unwrap_or(false),
        })
    }

    pub fn draws(&self) -> bool {
        self.show_in_game && self.allowed && self.system != Some(false) && self.radius > 0.0 && self.scale > 0.0
    }

    /// The parts the values ask for that the host does not draw (module documentation).
    pub fn not_drawn(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.quality.eq_ignore_ascii_case(AO_FULL_QUALITY) {
            out.push(format!("{} downsampling (drawn at full resolution)", self.quality));
        }
        if self.filter_size > 0.0 {
            out.push(format!("FilterSize {} (no filter drawn)", self.filter_size));
        }
        if self.history.iter().any(|h| *h > 0.0) {
            out.push("history convergence (no history)".into());
        }
        if self.ssao2 {
            out.push("SSAO2".into());
        }
        if self.angle_based {
            out.push("bAngleBasedSSAO".into());
        }
        out
    }

    pub fn line(&self) -> String {
        let skipped = self.not_drawn();
        format!(
            "bShowInGame {}, bAllowAmbientOcclusion {}, system AmbientOcclusion {}; radius {}, power {}, scale {}, bias {}, \
             min {}, attenuation {}, colour [{:.3}, {:.3}, {:.3}], fade {}..{} uu, halo threshold {} + {} per uu, halo \
             occlusion {}, {} ({} samples); not drawn: {}; {}",
            self.show_in_game,
            self.allowed,
            self.system.map_or("unread".into(), |b| b.to_string()),
            self.radius,
            self.power,
            self.scale,
            self.bias,
            self.min,
            self.attenuation,
            self.color[0],
            self.color[1],
            self.color[2],
            self.fade_min,
            self.fade_max,
            self.halo_threshold,
            self.halo_scale,
            self.halo_occlusion,
            self.quality,
            samples(&self.quality),
            if skipped.is_empty() { "nothing".to_string() } else { skipped.join(", ") },
            if self.draws() { "draws" } else { "does not draw (skipped)" },
        )
    }
}

/// One occluding sample's occlusion: 1, or for a halo (in front by more than the threshold at view depth `z`)
/// `1 / (1 + halo_occlusion * excess^2)`. `delta` is how far the scene is in front of the sample (uu); 0 when it is
/// not in front.
pub fn sample_occlusion(delta: f32, z: f32, p: &AoParams) -> f32 {
    if delta <= 0.0 {
        return 0.0;
    }
    let threshold = p.halo_threshold + p.halo_scale * z;
    if delta <= threshold {
        1.0
    } else {
        let excess = delta - threshold;
        1.0 / (1.0 + p.halo_occlusion.max(0.0) * excess * excess)
    }
}

/// The visibility of a pixel at view depth `z` with weighted occlusion `o` (module documentation).
pub fn ao_visibility(o: f32, z: f32, p: &AoParams) -> f32 {
    let occlusion = (p.scale * o.clamp(0.0, 1.0).powf(p.power.max(0.0)) - p.bias).clamp(0.0, 1.0);
    let v = (1.0 - occlusion).max(p.min);
    let span = (p.fade_max - p.fade_min).max(1e-3);
    let fade = ((z - p.fade_min) / span).clamp(0.0, 1.0);
    v + (1.0 - v) * fade
}

/// The inverse of `m` (`None` when it is singular or not finite), in `f64`.
pub fn inverse(m: &Mat4) -> Option<Mat4> {
    // Row-major copy: a[r][c] = m.cols[c][r].
    let mut a = [[0f64; 8]; 4];
    for (r, row) in a.iter_mut().enumerate() {
        for c in 0..4 {
            row[c] = f64::from(m.cols[c][r]);
        }
        row[4 + r] = 1.0;
    }
    // Gauss-Jordan elimination with partial pivoting.
    for col in 0..4 {
        let pivot = (col..4).max_by(|&x, &y| a[x][col].abs().total_cmp(&a[y][col].abs()))?;
        if a[pivot][col].abs() < 1e-12 || !a[pivot][col].is_finite() {
            return None;
        }
        a.swap(col, pivot);
        let d = a[col][col];
        for v in a[col].iter_mut() {
            *v /= d;
        }
        for r in 0..4 {
            if r != col {
                let k = a[r][col];
                if k != 0.0 {
                    for c in 0..8 {
                        a[r][c] -= k * a[col][c];
                    }
                }
            }
        }
    }
    let mut out = Mat4::IDENTITY;
    for (c, col) in out.cols.iter_mut().enumerate() {
        for (r, v) in col.iter_mut().enumerate() {
            *v = a[r][4 + c] as f32;
        }
    }
    out.is_finite().then_some(out)
}

/// `view_proj` for positions relative to `eye` (`view_proj x translate(eye)`), so the shader works near the origin.
pub fn eye_relative(view_proj: &Mat4, eye: [f32; 3]) -> Mat4 {
    let t = Mat4 { cols: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [eye[0], eye[1], eye[2], 1.0]] };
    view_proj.mul(&t)
}

// ---------------------------------------------------------------------------------------------- census

/// One effect's census of a view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectCensus {
    pub line: String,
    pub pixels: u64,
    /// Pixels whose amount is at least one 8-bit step (1/255).
    pub touched: u64,
    pub mean: f64,
    pub peak: f32,
}

impl EffectCensus {
    pub fn summary(&self) -> String {
        let pct = if self.pixels == 0 { 0.0 } else { 100.0 * self.touched as f64 / self.pixels as f64 };
        format!(
            "{}; of {} pixels: {} at >= 1/255 ({pct:.2}%), mean {:.4}, peak {:.3}",
            self.line, self.pixels, self.touched, self.mean, self.peak
        )
    }
}

/// A stats target and its readback buffer.
struct Stats {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    buffer: wgpu::Buffer,
    padded: u32,
    size: (u32, u32),
}

const STATS_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;

impl Stats {
    fn ensure(slot: &mut Option<Stats>, device: &wgpu::Device, size: (u32, u32)) {
        if slot.as_ref().is_some_and(|s| s.size == size) {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dof census"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: STATS_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let padded = (size.0 * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dof census readback"),
            size: u64::from(padded) * u64::from(size.1),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&Default::default());
        *slot = Some(Stats { texture, view, buffer, padded, size });
    }

    fn copy(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded),
                    rows_per_image: Some(self.size.1),
                },
            },
            wgpu::Extent3d { width: self.size.0, height: self.size.1, depth_or_array_layers: 1 },
        );
    }
}

/// What the capture shares with the passes.
#[derive(Default)]
struct Shared {
    census: bool,
    /// Lane V7-OPTIONS hook: the options menu's system switches (depth of field, ambient occlusion) set while the host
    /// runs (`crate::settings`); `None` keeps the value the pass was built with.
    system: [Option<Option<bool>>; 2],
    /// Per effect (depth of field, ambient occlusion): this frame's line, and the readback when drawn.
    lines: [Option<String>; 2],
    readback: [Option<(wgpu::Buffer, u32, (u32, u32))>; 2],
}

/// The capture's handle on the two passes.
#[derive(Clone, Default)]
pub struct DofHandle(Arc<Mutex<Shared>>);

impl DofHandle {
    /// Asks the passes to write their census stats on every frame from now on.
    pub fn request_census(&self) {
        if let Ok(mut s) = self.0.lock() {
            s.census = true;
        }
    }

    fn set(&self, index: usize, line: Option<String>, readback: Option<(wgpu::Buffer, u32, (u32, u32))>) {
        if let Ok(mut s) = self.0.lock() {
            s.lines[index] = line;
            s.readback[index] = readback;
        }
    }

    /// Lane V7-OPTIONS hook: sets the system switches from the host's settings (the next frame).
    pub fn set_system(&self, dof: Option<bool>, ao: Option<bool>) {
        if let Ok(mut s) = self.0.lock() {
            s.system = [Some(dof), Some(ao)];
        }
    }

    /// Lane V7-OPTIONS hook: effect `index`'s switch, the settings' when set, else `built`.
    fn system_or(&self, index: usize, built: Option<bool>) -> Option<bool> {
        self.0.lock().ok().and_then(|s| s.system[index]).unwrap_or(built)
    }

    fn census_on(&self) -> bool {
        self.0.lock().map(|s| s.census).unwrap_or(false)
    }

    /// The census of the last frame encoded and submitted, depth of field then ambient occlusion; `None` for an
    /// effect whose pass did not run (not installed).
    pub fn read(&self, device: &wgpu::Device) -> Result<[Option<EffectCensus>; 2], String> {
        let s = self.0.lock().map_err(|_| "the dof state lock is poisoned")?;
        let mut out = [None, None];
        for (i, slot) in out.iter_mut().enumerate() {
            let Some(line) = &s.lines[i] else { continue };
            let mut c = EffectCensus { line: line.clone(), ..EffectCensus::default() };
            if let Some((buffer, padded, (width, height))) = &s.readback[i] {
                let slice = buffer.slice(..);
                let mapped = Arc::new(Mutex::new(None));
                let done = Arc::clone(&mapped);
                slice.map_async(wgpu::MapMode::Read, move |r| {
                    if let Ok(mut slot) = done.lock() {
                        *slot = Some(r);
                    }
                });
                device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
                match mapped.lock().map_err(|_| "the dof readback callback panicked")?.take() {
                    Some(Ok(())) => {}
                    Some(Err(e)) => return Err(e.to_string()),
                    None => return Err("the dof readback was not mapped".into()),
                }
                let mut sum = 0f64;
                {
                    let data = slice.get_mapped_range().map_err(|e| e.to_string())?;
                    for y in 0..*height as usize {
                        let row = &data[y * *padded as usize..][..*width as usize * 4];
                        for px in row.chunks_exact(4) {
                            let v = f32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                            c.pixels += 1;
                            c.touched += u64::from(v >= 1.0 / 255.0);
                            c.peak = c.peak.max(v);
                            sum += f64::from(v);
                        }
                    }
                }
                buffer.unmap();
                c.mean = if c.pixels == 0 { 0.0 } else { sum / c.pixels as f64 };
            }
            *slot = Some(c);
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------------------------- shared GPU helpers

const FULLSCREEN: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, y * 2.0 - 1.0, 0.0, 1.0);
}
"#;

fn texture_entry(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
        count: None,
    }
}

fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        vertex: wgpu::VertexState { module: shader, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn draw(encoder: &mut wgpu::CommandEncoder, label: &str, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, target: &wgpu::TextureView) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

/// `N` floats as little-endian bytes, on the stack.
fn bytes_of<const N: usize, const B: usize>(floats: [f32; N]) -> [u8; B] {
    let mut out = [0u8; B];
    for (chunk, f) in out.chunks_exact_mut(4).zip(floats) {
        chunk.copy_from_slice(&f.to_le_bytes());
    }
    out
}

fn uniform(device: &wgpu::Device, label: &str, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn colour_target(device: &wgpu::Device, label: &str, size: (u32, u32)) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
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

/// A 1x1 depth texture bound where no view model depth exists (the shader does not read it then).
fn dummy_depth(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("dof no foreground"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

// ---------------------------------------------------------------------------------------------- depth of field pass

const DOF_SHADER: &str = r#"
struct Params {
    // focus distance, inner radius, falloff exponent, min
    a: vec4<f32>,
    // max near, max far, radius (small pixels), sigma
    b: vec4<f32>,
    // direction x, y; scene near plane; view model near plane (0: no view model depth)
    c: vec4<f32>,
    // full width, height; small width, height
    size: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var blur_tex: texture_2d<f32>;
@group(0) @binding(4) var depth_tex: texture_depth_2d;
@group(0) @binding(5) var fg_tex: texture_depth_2d;

const DOWNSAMPLE: i32 = 4;
const MAX_TAPS: i32 = 64;

fn view_z(c: vec2<i32>) -> f32 {
    if (p.c.w > 0.0) {
        let f = textureLoad(fg_tex, c, 0);
        if (f > 0.0) {
            return p.c.w / f;
        }
    }
    let d = textureLoad(depth_tex, c, 0);
    if (d <= 0.0) {
        return 3.0e38;
    }
    return p.c.z / d;
}

fn unfocus(z: f32) -> f32 {
    let rel = z - p.a.x;
    var cap = p.b.y;
    if (rel < 0.0) {
        cap = p.b.x;
    }
    var ratio = 1.0;
    if (p.a.y > 0.0) {
        ratio = min(abs(rel) / p.a.y, 1.0);
    } else if (rel == 0.0) {
        ratio = 0.0;
    }
    return max(min(max(pow(ratio, max(p.a.z, 0.0)), p.a.w), cap), 0.0);
}

// Quarter resolution: the scene premultiplied by each pixel's unfocused fraction, the fraction in alpha.
@fragment
fn fs_down(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let full = vec2<i32>(p.size.xy);
    let base = vec2<i32>(pos.xy) * DOWNSAMPLE;
    var sum = vec4<f32>(0.0);
    for (var j = 0; j < DOWNSAMPLE; j++) {
        for (var i = 0; i < DOWNSAMPLE; i++) {
            let c = clamp(base + vec2<i32>(i, j), vec2<i32>(0), full - vec2<i32>(1));
            let u = unfocus(view_z(c));
            sum += vec4<f32>(textureLoad(src, c, 0).rgb * u, u);
        }
    }
    return sum / f32(DOWNSAMPLE * DOWNSAMPLE);
}

// One direction of the separable Gaussian, at quarter resolution.
@fragment
fn fs_blur(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let small = vec2<i32>(p.size.zw);
    let here = vec2<i32>(pos.xy);
    let dir = vec2<i32>(p.c.xy);
    let taps = min(i32(ceil(p.b.z)), MAX_TAPS);
    let sigma = max(p.b.w, 1e-3);
    var sum = vec4<f32>(0.0);
    var weight = 0.0;
    for (var k = -taps; k <= taps; k++) {
        let x = f32(k);
        if (abs(x) > p.b.z + 1e-4 && k != 0) {
            continue;
        }
        let w = exp(-(x * x) / (2.0 * sigma * sigma));
        let c = clamp(here + dir * k, vec2<i32>(0), small - vec2<i32>(1));
        sum += textureLoad(src, c, 0) * w;
        weight += w;
    }
    return sum / weight;
}

fn composite(pos: vec2<f32>) -> vec4<f32> {
    let here = vec2<i32>(pos);
    let sharp = textureLoad(src, here, 0);
    let u = unfocus(view_z(here));
    let uv = pos / (p.size.zw * f32(DOWNSAMPLE));
    let b = textureSampleLevel(blur_tex, samp, uv, 0.0);
    var blurred = sharp.rgb;
    if (b.a > 1e-4) {
        blurred = b.rgb / b.a;
    }
    return vec4<f32>(mix(sharp.rgb, blurred, u), u);
}

@fragment
fn fs_composite(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = composite(pos.xy);
    return vec4<f32>(c.rgb, textureLoad(src, vec2<i32>(pos.xy), 0).a);
}

// The census: each pixel's unfocused fraction.
@fragment
fn fs_stats(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(unfocus(view_z(vec2<i32>(pos.xy))), 0.0, 0.0, 1.0);
}
"#;

/// Bytes of the depth of field uniform: four `vec4`s.
const DOF_PARAMS_BYTES: usize = 64;

/// The bind groups of one frame shape, and the views they were made for.
struct DofGroups {
    key: (wgpu::TextureView, wgpu::TextureView, Option<wgpu::TextureView>),
    down: wgpu::BindGroup,
    blur_h: wgpu::BindGroup,
    blur_v: wgpu::BindGroup,
    composite: wgpu::BindGroup,
}

/// The depth of field pass (module documentation), installed in the chain's Uber slot.
pub struct DofPass {
    uber: Option<ChainEffect>,
    system: Option<bool>,
    handle: DofHandle,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    down: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    composite: wgpu::RenderPipeline,
    stats_pipeline: wgpu::RenderPipeline,
    /// Uniforms: the full-resolution passes', the horizontal blur's, the vertical blur's.
    params: [wgpu::Buffer; 3],
    no_foreground: wgpu::TextureView,
    /// The quarter-resolution targets (downsampled, horizontal blur, vertical blur) and their size.
    small: Option<((u32, u32), [wgpu::TextureView; 3])>,
    groups: Vec<DofGroups>,
    stats: Option<Stats>,
    /// This frame's values, from [`PostPass::active`].
    frame: Option<DofParams>,
}

impl DofPass {
    /// The pass, drawing with the chain's Uber entry `uber` and the `DepthOfField` system setting `system`, and the
    /// handle a capture asks for its census through (shared with [`AoPass::new`]).
    pub fn new(device: &wgpu::Device, uber: Option<ChainEffect>, system: Option<bool>, handle: DofHandle) -> DofPass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("dof shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{FULLSCREEN}{DOF_SHADER}").into()),
        });
        let float = wgpu::TextureSampleType::Float { filterable: true };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("dof"),
            entries: &[
                texture_entry(0, float),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                uniform_entry(2),
                texture_entry(3, float),
                texture_entry(4, wgpu::TextureSampleType::Depth),
                texture_entry(5, wgpu::TextureSampleType::Depth),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("dof"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("dof upsample"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        DofPass {
            uber,
            system,
            handle,
            down: pipeline(device, &pipeline_layout, &shader, "fs_down", SCENE_FORMAT),
            blur: pipeline(device, &pipeline_layout, &shader, "fs_blur", SCENE_FORMAT),
            composite: pipeline(device, &pipeline_layout, &shader, "fs_composite", SCENE_FORMAT),
            stats_pipeline: pipeline(device, &pipeline_layout, &shader, "fs_stats", STATS_FORMAT),
            params: std::array::from_fn(|_| uniform(device, "dof params", DOF_PARAMS_BYTES as u64)),
            no_foreground: dummy_depth(device),
            layout,
            sampler,
            small: None,
            groups: Vec::new(),
            stats: None,
            frame: None,
        }
    }

    fn group(&self, device: &wgpu::Device, src: &wgpu::TextureView, params: usize, blur: &wgpu::TextureView, depth: &wgpu::TextureView, fg: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("dof"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.params[params].as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(blur) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(depth) },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(fg) },
            ],
        })
    }
}

fn dof_bytes(p: &DofParams, focus: f32, dir: [f32; 2], near: f32, fg_near: f32, size: (u32, u32)) -> [u8; DOF_PARAMS_BYTES] {
    let small = (size.0.div_ceil(DOWNSAMPLE).max(1), size.1.div_ceil(DOWNSAMPLE).max(1));
    let (radius, sigma) = dof_radius(p.kernel, size.0);
    bytes_of([
        focus,
        p.inner_radius,
        p.falloff,
        p.min,
        p.max_near,
        p.max_far,
        radius,
        sigma,
        dir[0],
        dir[1],
        near,
        fg_near,
        size.0 as f32,
        size.1 as f32,
        small.0 as f32,
        small.1 as f32,
    ])
}

impl PostPass for DofPass {
    fn active(&mut self, frame: &PostFrame<'_>) -> bool {
        let params = DofParams::of(frame.settings, self.uber.as_ref(), self.handle.system_or(0, self.system)); // V7-OPTIONS
        let census = self.handle.census_on();
        let line = match &params {
            Some(p) => p.line(frame.size.0, frame.eye),
            None => "depth of field values not read: skipped".into(),
        };
        self.frame = params.filter(DofParams::draws);
        if census {
            // The readback, when the pass draws, is set by `encode`.
            self.handle.set(0, Some(line), None);
        }
        self.frame.is_some()
    }

    fn encode(&mut self, frame: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, output: &wgpu::TextureView) {
        let _p = crate::profile::scope("post: depth of field");
        let Some(p) = self.frame.clone() else { return };
        let (device, size) = (frame.device, frame.size);
        let near = crate::post::outline::near_plane(frame.view_proj);
        let (fg_view, fg_near) = match frame.foreground {
            Some((v, n)) if n > 0.0 => (v.clone(), n),
            _ => (self.no_foreground.clone(), 0.0),
        };
        let focus = p.focus(frame.eye);
        frame.queue.write_buffer(&self.params[0], 0, &dof_bytes(&p, focus, [0.0, 0.0], near, fg_near, size));
        frame.queue.write_buffer(&self.params[1], 0, &dof_bytes(&p, focus, [1.0, 0.0], near, fg_near, size));
        frame.queue.write_buffer(&self.params[2], 0, &dof_bytes(&p, focus, [0.0, 1.0], near, fg_near, size));
        let small = (size.0.div_ceil(DOWNSAMPLE).max(1), size.1.div_ceil(DOWNSAMPLE).max(1));
        if self.small.as_ref().is_none_or(|(s, _)| *s != small) {
            self.small = Some((small, std::array::from_fn(|_| colour_target(device, "dof small", small))));
            self.groups.clear();
        }
        let key = (input.clone(), frame.depth.clone(), (fg_near > 0.0).then(|| fg_view.clone()));
        let index = match self.groups.iter().position(|g| g.key == key) {
            Some(i) => i,
            None => {
                let Some((_, [a, b, c])) = &self.small else { return };
                let groups = DofGroups {
                    // Binding 3 is unused by the downsample; it binds `c`, not the target `a`.
                    down: self.group(device, input, 0, c, frame.depth, &fg_view),
                    blur_h: self.group(device, a, 1, a, frame.depth, &fg_view),
                    blur_v: self.group(device, b, 2, b, frame.depth, &fg_view),
                    composite: self.group(device, input, 0, c, frame.depth, &fg_view),
                    key,
                };
                if self.groups.len() >= 4 {
                    self.groups.remove(0);
                }
                self.groups.push(groups);
                self.groups.len() - 1
            }
        };
        let Some((_, [a, b, c])) = &self.small else { return };
        let g = &self.groups[index];
        draw(encoder, "dof downsample", &self.down, &g.down, a);
        draw(encoder, "dof blur", &self.blur, &g.blur_h, b);
        draw(encoder, "dof blur", &self.blur, &g.blur_v, c);
        draw(encoder, "dof composite", &self.composite, &g.composite, output);
        if self.handle.census_on() {
            Stats::ensure(&mut self.stats, device, size);
            if let Some(s) = &self.stats {
                draw(encoder, "dof census", &self.stats_pipeline, &g.composite, &s.view);
                s.copy(encoder);
                let line = p.line(size.0, frame.eye);
                self.handle.set(0, Some(line), Some((s.buffer.clone(), s.padded, s.size)));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------- ambient occlusion pass

const AO_SHADER: &str = r#"
struct Params {
    rel_vp: mat4x4<f32>,
    inv_rel_vp: mat4x4<f32>,
    // radius, power, scale, bias
    a: vec4<f32>,
    // min, attenuation, fade min, fade max
    b: vec4<f32>,
    // halo threshold, halo scale, halo occlusion, samples
    c: vec4<f32>,
    // occlusion colour rgb, scene near plane
    d: vec4<f32>,
    // full width, height
    size: vec4<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var<uniform> p: Params;
@group(0) @binding(2) var depth_tex: texture_depth_2d;

// A fixed 4x4 ordered pattern: each pixel's rotation of the sample set, so captures are deterministic.
const PATTERN: array<f32, 16> = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
const GOLDEN_ANGLE: f32 = 2.39996323;
const TAU: f32 = 6.28318531;

fn size_i() -> vec2<i32> {
    return vec2<i32>(p.size.xy);
}

fn depth_at(c: vec2<i32>) -> f32 {
    return textureLoad(depth_tex, clamp(c, vec2<i32>(0), size_i() - vec2<i32>(1)), 0);
}

// The eye-relative position of pixel `c` with depth `d` (d > 0).
fn position(c: vec2<i32>, d: f32) -> vec3<f32> {
    let uv = (vec2<f32>(c) + vec2<f32>(0.5)) / p.size.xy;
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let h = p.inv_rel_vp * ndc;
    return h.xyz / h.w;
}

fn neighbour(c: vec2<i32>, off: vec2<i32>, here: vec3<f32>) -> vec3<f32> {
    let d = depth_at(c + off);
    if (d <= 0.0) {
        return here;
    }
    return position(c + off, d);
}

fn amount(c: vec2<i32>) -> f32 {
    let d = depth_at(c);
    if (d <= 0.0) {
        return 0.0;
    }
    let pos = position(c, d);
    let z = p.d.w / d;
    // The normal from the nearer neighbour on each axis (so an edge does not tilt it).
    let r = neighbour(c, vec2<i32>(1, 0), pos) - pos;
    let l = pos - neighbour(c, vec2<i32>(-1, 0), pos);
    let u = neighbour(c, vec2<i32>(0, 1), pos) - pos;
    let o = pos - neighbour(c, vec2<i32>(0, -1), pos);
    var dx = r;
    if (dot(l, l) < dot(r, r)) {
        dx = l;
    }
    var dy = u;
    if (dot(o, o) < dot(u, u)) {
        dy = o;
    }
    var n = cross(dx, dy);
    if (dot(n, n) < 1e-12) {
        return 0.0;
    }
    n = normalize(n);
    if (dot(n, pos) > 0.0) {
        n = -n;
    }
    var t = vec3<f32>(1.0, 0.0, 0.0);
    if (abs(n.x) > 0.9) {
        t = vec3<f32>(0.0, 1.0, 0.0);
    }
    let tangent = normalize(cross(t, n));
    let bitangent = cross(n, tangent);
    let rot = PATTERN[(c.y & 3) * 4 + (c.x & 3)] * (TAU / 16.0);
    let count = i32(p.c.w);
    var occ = 0.0;
    var weight = 0.0;
    for (var i = 0; i < count; i++) {
        let fi = f32(i);
        let cz = (fi + 0.5) / f32(count);
        let sz = sqrt(max(1.0 - cz * cz, 0.0));
        let phi = fi * GOLDEN_ANGLE + rot;
        let dir = tangent * (sz * cos(phi)) + bitangent * (sz * sin(phi)) + n * cz;
        let k = (fi + 1.0) / f32(count);
        let dist = p.a.x * mix(0.1, 1.0, k * k);
        let s = pos + dir * dist;
        let w = 1.0 / (1.0 + p.b.y * dist);
        weight += w;
        let clip = p.rel_vp * vec4<f32>(s, 1.0);
        if (clip.w <= 0.0) {
            continue;
        }
        let ndc = clip.xy / clip.w;
        let px = vec2<i32>(floor(vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5) * p.size.xy));
        if (any(px < vec2<i32>(0)) || any(px >= size_i())) {
            continue;
        }
        let sd = depth_at(px);
        if (sd <= 0.0) {
            continue;
        }
        let delta = clip.w - p.d.w / sd;
        if (delta <= 0.0) {
            continue;
        }
        let threshold = p.c.x + p.c.y * z;
        var so = 1.0;
        if (delta > threshold) {
            let e = delta - threshold;
            so = 1.0 / (1.0 + max(p.c.z, 0.0) * e * e);
        }
        occ += so * w;
    }
    let ow = occ / max(weight, 1e-6);
    let occlusion = clamp(p.a.z * pow(clamp(ow, 0.0, 1.0), max(p.a.y, 0.0)) - p.a.w, 0.0, 1.0);
    let v = max(1.0 - occlusion, p.b.x);
    let fade = clamp((z - p.b.z) / max(p.b.w - p.b.z, 1e-3), 0.0, 1.0);
    return 1.0 - mix(v, 1.0, fade);
}

@fragment
fn fs_ao(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(pos.xy);
    let s = textureLoad(src, c, 0);
    let a = amount(c);
    return vec4<f32>(mix(s.rgb, p.d.rgb, a), s.a);
}

@fragment
fn fs_stats(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(amount(vec2<i32>(pos.xy)), 0.0, 0.0, 1.0);
}
"#;

/// Bytes of the ambient occlusion uniform: two matrices and five `vec4`s.
const AO_PARAMS_BYTES: usize = 208;

/// The ambient occlusion pass (module documentation), installed in the chain's AO slot.
pub struct AoPass {
    entry: Option<ChainEffect>,
    system: Option<bool>,
    handle: DofHandle,
    layout: wgpu::BindGroupLayout,
    ao: wgpu::RenderPipeline,
    stats_pipeline: wgpu::RenderPipeline,
    params: wgpu::Buffer,
    groups: Vec<((wgpu::TextureView, wgpu::TextureView), wgpu::BindGroup)>,
    stats: Option<Stats>,
    /// This frame's values and uniform bytes, from [`PostPass::active`].
    frame: Option<(AoParams, [u8; AO_PARAMS_BYTES])>,
}

impl AoPass {
    /// The pass, drawing with the chain's AO entry `entry` and the `AmbientOcclusion` system setting `system`.
    pub fn new(device: &wgpu::Device, entry: Option<ChainEffect>, system: Option<bool>, handle: DofHandle) -> AoPass {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ao shader"),
            source: wgpu::ShaderSource::Wgsl(format!("{FULLSCREEN}{AO_SHADER}").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ao"),
            entries: &[
                texture_entry(0, wgpu::TextureSampleType::Float { filterable: true }),
                uniform_entry(1),
                texture_entry(2, wgpu::TextureSampleType::Depth),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ao"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        AoPass {
            entry,
            system,
            handle,
            ao: pipeline(device, &pipeline_layout, &shader, "fs_ao", SCENE_FORMAT),
            stats_pipeline: pipeline(device, &pipeline_layout, &shader, "fs_stats", STATS_FORMAT),
            params: uniform(device, "ao params", AO_PARAMS_BYTES as u64),
            layout,
            groups: Vec::new(),
            stats: None,
            frame: None,
        }
    }
}

fn ao_bytes(p: &AoParams, rel_vp: &Mat4, inv: &Mat4, near: f32, size: (u32, u32)) -> [u8; AO_PARAMS_BYTES] {
    let mut f = [0f32; AO_PARAMS_BYTES / 4];
    let mut at = 0;
    for m in [rel_vp, inv] {
        for col in m.cols {
            f[at..at + 4].copy_from_slice(&col);
            at += 4;
        }
    }
    let rest = [
        p.radius,
        p.power,
        p.scale,
        p.bias,
        p.min,
        p.attenuation,
        p.fade_min,
        p.fade_max,
        p.halo_threshold,
        p.halo_scale,
        p.halo_occlusion,
        samples(&p.quality) as f32,
        p.color[0],
        p.color[1],
        p.color[2],
        near,
        size.0 as f32,
        size.1 as f32,
        0.0,
        0.0,
    ];
    f[at..at + rest.len()].copy_from_slice(&rest);
    bytes_of(f)
}

impl PostPass for AoPass {
    fn active(&mut self, frame: &PostFrame<'_>) -> bool {
        let census = self.handle.census_on();
        let system = self.handle.system_or(1, self.system); // V7-OPTIONS
        let params = self.entry.as_ref().and_then(|e| AoParams::of(e, frame.settings, system));
        let rel = eye_relative(frame.view_proj, frame.eye);
        let inv = inverse(&rel);
        if census {
            let line = match (&params, &inv) {
                (Some(p), Some(_)) => p.line(),
                (Some(p), None) => format!("{}; the view matrix does not invert: skipped", p.line()),
                (None, _) => "ambient occlusion values not read: skipped".into(),
            };
            self.handle.set(1, Some(line), None);
        }
        let near = crate::post::outline::near_plane(frame.view_proj);
        self.frame = match (params.filter(AoParams::draws), inv) {
            (Some(p), Some(inv)) => {
                let bytes = ao_bytes(&p, &rel, &inv, near, frame.size);
                Some((p, bytes))
            }
            _ => None,
        };
        self.frame.is_some()
    }

    fn encode(&mut self, frame: &PostFrame<'_>, encoder: &mut wgpu::CommandEncoder, input: &wgpu::TextureView, output: &wgpu::TextureView) {
        let _p = crate::profile::scope("post: ambient occlusion");
        let Some((p, bytes)) = &self.frame else { return };
        frame.queue.write_buffer(&self.params, 0, bytes);
        let key = (input.clone(), frame.depth.clone());
        let index = match self.groups.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                let group = frame.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("ao"),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(input) },
                        wgpu::BindGroupEntry { binding: 1, resource: self.params.as_entire_binding() },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(frame.depth) },
                    ],
                });
                if self.groups.len() >= 4 {
                    self.groups.remove(0);
                }
                self.groups.push((key, group));
                self.groups.len() - 1
            }
        };
        let group = &self.groups[index].1;
        draw(encoder, "ambient occlusion", &self.ao, group, output);
        if self.handle.census_on() {
            let line = p.line();
            Stats::ensure(&mut self.stats, frame.device, frame.size);
            if let Some(s) = &self.stats {
                draw(encoder, "ao census", &self.stats_pipeline, group, &s.view);
                s.copy(encoder);
                self.handle.set(1, Some(line), Some((s.buffer.clone(), s.padded, s.size)));
            }
        }
    }
}

#[cfg(test)]
mod tests;
