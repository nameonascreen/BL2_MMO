//! Lane R8-UPINV (BL2_MMO fork, AI-assisted, Claude Code). 3D weapon thumbnails for the inventory: each loadout
//! weapon's gun, as the fork's own view model loaded it (`crate::weapon::view::ViewModel`: its package mesh, drawn
//! fragments, textures and weapon paint), drawn alone in its bind pose from a fixed studio camera into a small image.
//!
//! **Ported from upstream BL2_ReBased** (MIT, the same project) `3c058ca2` (VP-INV2), `0921c439` (VP-INV3) and
//! `73bff798` (P3), `crates/ow-host/src/inventory_thumbs.rs` (its header: "AI-assisted (Antigravity / Gemini 4
//! Neon)"): the idea and the camera, not the code. Upstream assembled the gun again through its own view model,
//! skinned mesh and material library, which the fork does not have; here the fork's view model draws its own gun. The
//! camera numbers are upstream's host choices: thumbnail 256 x 112 drawn at twice the size and averaged down, vertical
//! field of view 26 degrees, yaw 104 degrees (the muzzle to the left, turned 14 degrees toward the camera), pitch -7
//! degrees, a margin of about 5.5 px. Upstream's comic ink, drop shadow, LRU cache and GPU cell compositor are not
//! taken (the fork's post chain draws the ink on the scene, not here; the thumbnails are few and made once per
//! weapon). Lighting is the viewer's fixed sun and sky (`crate::render::Lighting::viewer`), and the HDR result is
//! clamped and encoded to sRGB (public sRGB transfer function) with no exposure or grading.
//!
//! Every presentation rule here is a host choice, **UNVERIFIED** against the game's own item thumbnails (the game
//! renders its inventory cells natively; that code was not read).

use ow_core::units::Rotator;

use crate::frame::{Mat4, perspective_reverse_z_infinite, rotator_axes, view_matrix};
use crate::render::{DEPTH_FORMAT, Lighting};
use crate::weapon::view::ViewModel;

/// The thumbnail's size, px (upstream's `WEAPON_THUMB_WIDTH` x `WEAPON_THUMB_HEIGHT`).
pub const WIDTH: u32 = 256;
pub const HEIGHT: u32 = 112;
/// Drawn at this many times the size, then averaged down.
const SUPERSAMPLE: u32 = 2;
/// Upstream's camera (module documentation).
pub const FOV_DEG: f32 = 26.0;
pub const YAW_DEG: f64 = 104.0;
pub const PITCH_DEG: f64 = -7.0;
pub const MARGIN_PX: f64 = 5.5;

/// A finished thumbnail: sRGB, premultiplied alpha, `WIDTH` x `HEIGHT`.
#[derive(Debug, Clone, PartialEq)]
pub struct Thumb {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Thumb {
    /// Pixels the gun covers.
    pub fn covered(&self) -> usize {
        self.rgba.chunks_exact(4).filter(|p| p[3] > 0).count()
    }
}

fn degrees_to_units(d: f64) -> i32 {
    (d * 65536.0 / 360.0).round() as i32
}

/// The studio camera for a gun whose bounds are `lo`..`hi` (its own frame): the eye placed along the camera's
/// backward axis far enough that every corner of the box fits inside the picture less the margin. `None` for an
/// empty box or a projection the frame code refuses.
pub fn camera(lo: [f32; 3], hi: [f32; 3], width: u32, height: u32) -> Option<(Mat4, [f32; 3])> {
    if (0..3).any(|i| !(lo[i].is_finite() && hi[i].is_finite() && lo[i] <= hi[i])) || width == 0 || height == 0 {
        return None;
    }
    // Upstream's yaw puts the camera across a gun whose barrel runs along X. The fork's gestalt meshes were seen with
    // the barrel along Y (the first thumbnails looked down the barrel), so the camera faces the box's longer
    // horizontal side: yaw turned back by a quarter when Y is the longer one, which put the muzzle on the left as
    // upstream frames it (the other quarter put it on the right; host choice, UNVERIFIED).
    let quarter = if hi[1] - lo[1] > hi[0] - lo[0] { -90.0 } else { 0.0 };
    let rotation = Rotator::new(degrees_to_units(PITCH_DEG), degrees_to_units(YAW_DEG + quarter), 0);
    let [f, r, u] = rotator_axes(rotation);
    let centre = [0, 1, 2].map(|i| (f64::from(lo[i]) + f64::from(hi[i])) / 2.0);
    let aspect = f64::from(width) / f64::from(height);
    let tan_v = (f64::from(FOV_DEG).to_radians() / 2.0).tan();
    // The margin taken off each side, as a fraction of the half size.
    let shrink_v = 1.0 - 2.0 * MARGIN_PX / f64::from(height);
    let shrink_h = 1.0 - 2.0 * MARGIN_PX / f64::from(width);
    let (tv, th) = (tan_v * shrink_v, tan_v * aspect * shrink_h);
    let mut dist: f64 = 0.0;
    for k in 0..8 {
        let c = [0, 1, 2].map(|i| if k & (1 << i) == 0 { f64::from(lo[i]) } else { f64::from(hi[i]) } - centre[i]);
        let dot = |a: [f64; 3]| a[0] * c[0] + a[1] * c[1] + a[2] * c[2];
        let (x, y, z) = (dot(r), dot(u), dot(f));
        dist = dist.max(x.abs() / th - z).max(y.abs() / tv - z);
    }
    let dist = dist.max(1.0);
    let eye = [0, 1, 2].map(|i| (centre[i] - f[i] * dist) as f32);
    let near = (dist * 0.05).max(0.5) as f32;
    let projection = perspective_reverse_z_infinite(FOV_DEG, aspect as f32, near)?;
    Some((projection.mul(&view_matrix(eye, rotation)?), eye))
}

/// IEEE 754 half to single (the public binary16 layout).
fn half_to_f32(h: u16) -> f32 {
    let sign = if h & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exp = i32::from((h >> 10) & 0x1f);
    let frac = f32::from(h & 0x3ff);
    match exp {
        0 => sign * frac * 2f32.powi(-24),
        31 => {
            if frac == 0.0 {
                sign * f32::INFINITY
            } else {
                f32::NAN
            }
        }
        e => sign * (1.0 + frac / 1024.0) * 2f32.powi(e - 15),
    }
}

/// Linear to sRGB (the public transfer function), 0..=1.
fn encode_srgb(c: f32) -> f32 {
    let c = if c.is_finite() { c.clamp(0.0, 1.0) } else { 0.0 };
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// Averages `s` x `s` blocks of a linear premultiplied RGBA float image (`w` x `h`) and encodes sRGB, premultiplied.
pub fn downsample(src: &[[f32; 4]], w: u32, h: u32, s: u32) -> Thumb {
    let (ow, oh) = (w / s.max(1), h / s.max(1));
    let mut rgba = Vec::with_capacity((ow * oh * 4) as usize);
    let n = (s * s) as f32;
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0.0f32; 4];
            for dy in 0..s {
                for dx in 0..s {
                    let p = src[((y * s + dy) * w + x * s + dx) as usize];
                    let a = if p[3].is_finite() { p[3].clamp(0.0, 1.0) } else { 0.0 };
                    for k in 0..3 {
                        acc[k] += if p[k].is_finite() { p[k].max(0.0) * a } else { 0.0 };
                    }
                    acc[3] += a;
                }
            }
            let a = acc[3] / n;
            for k in 0..3 {
                // Encode the un-premultiplied colour, then premultiply again.
                let c = if acc[3] > 0.0 { acc[k] / acc[3] } else { 0.0 };
                rgba.push((encode_srgb(c) * a * 255.0 + 0.5) as u8);
            }
            rgba.push((a * 255.0 + 0.5) as u8);
        }
    }
    Thumb { width: ow, height: oh, rgba }
}

/// Draws `view`'s gun into a thumbnail on `device` (its own submission; blocks until read back). `format` is the
/// format the view model was attached for (the scene's HDR format, `Rgba16Float`). `Ok(None)` without a gun.
pub fn render(view: &mut ViewModel, device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Result<Option<Thumb>, String> {
    let Some((lo, hi)) = view.gun_bounds() else { return Ok(None) };
    render_with(device, queue, format, lo, hi, &mut |queue, encoder, cv, dv, view_proj| {
        view.encode_gun_alone(queue, encoder, cv, dv, view_proj, &Lighting::viewer())
    })
}

/// The encode step of [`render_with`]: draws into the colour and depth views with the thumbnail camera's matrix;
/// false when there was nothing to draw.
pub type EncodeThumb<'a> =
    dyn FnMut(&wgpu::Queue, &mut wgpu::CommandEncoder, &wgpu::TextureView, &wgpu::TextureView, &Mat4) -> Result<bool, String> + 'a;

/// BL2_MMO fork: a thumbnail of whatever `encode` draws inside the bounds `lo`..`hi` (model space), with the
/// thumbnail camera ([`camera`]); `format` must be `Rgba16Float` (the read-back below).
pub fn render_with(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    lo: [f32; 3],
    hi: [f32; 3],
    encode: &mut EncodeThumb<'_>,
) -> Result<Option<Thumb>, String> {
    if format != wgpu::TextureFormat::Rgba16Float {
        return Err(format!("thumbnails read back Rgba16Float targets, not {format:?}"));
    }
    let (w, h) = (WIDTH * SUPERSAMPLE, HEIGHT * SUPERSAMPLE);
    let (view_proj, _) = camera(lo, hi, w, h).ok_or("the thumbnail camera is refused")?;
    let make = |label: &'static str, format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let colour = make("inventory thumbnail", format, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
    let depth = make("inventory thumbnail depth", DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
    let (cv, dv) = (colour.create_view(&Default::default()), depth.create_view(&Default::default()));
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("inventory thumbnail") });
    if !encode(queue, &mut encoder, &cv, &dv, &view_proj)? {
        return Ok(None);
    }
    let row = w * 8; // a multiple of 256 for these sizes
    debug_assert_eq!(row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("inventory thumbnail read-back"),
        size: u64::from(row * h),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        colour.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| format!("thumbnail read-back: {e}"))?;
    let data = slice.get_mapped_range().map_err(|e| format!("thumbnail read-back: {e:?}"))?;
    let px: Vec<[f32; 4]> = data
        .chunks_exact(8)
        .map(|c| {
            let hf = |i: usize| half_to_f32(u16::from_le_bytes([c[i], c[i + 1]]));
            [hf(0), hf(2), hf(4), hf(6)]
        })
        .collect();
    drop(data);
    buffer.unmap();
    Ok(Some(downsample(&px, w, h, SUPERSAMPLE)))
}

/// `thumb` (premultiplied sRGB) over `dst` (sRGB, `dw` x `dh`), its top-left at `(x, y)` and scaled to `tw` x `th`
/// (nearest), clipped to the picture.
pub fn blit(dst: &mut [u8], dw: u32, dh: u32, thumb: &Thumb, x: i32, y: i32, tw: u32, th: u32) {
    if tw == 0 || th == 0 || thumb.width == 0 || thumb.height == 0 {
        return;
    }
    for j in 0..th {
        let py = y + j as i32;
        if py < 0 || py >= dh as i32 {
            continue;
        }
        let sy = (u64::from(j) * u64::from(thumb.height) / u64::from(th)) as u32;
        for i in 0..tw {
            let px = x + i as i32;
            if px < 0 || px >= dw as i32 {
                continue;
            }
            let sx = (u64::from(i) * u64::from(thumb.width) / u64::from(tw)) as u32;
            let s = ((sy * thumb.width + sx) * 4) as usize;
            let d = ((py as u32 * dw + px as u32) * 4) as usize;
            let (Some(sp), Some(dp)) = (thumb.rgba.get(s..s + 4), dst.get_mut(d..d + 4)) else { continue };
            let a = u32::from(sp[3]);
            if a == 0 {
                continue;
            }
            for k in 0..3 {
                dp[k] = (u32::from(sp[k]) + u32::from(dp[k]) * (255 - a) / 255).min(255) as u8;
            }
            dp[3] = (a + u32::from(dp[3]) * (255 - a) / 255).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests;
