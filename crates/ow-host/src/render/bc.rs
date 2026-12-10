//! Owner: lane R8-UPRENDER (BL2_MMO fork). Block-compressed texture upload: PF_DXT1 and PF_DXT5 textures go to the
//! GPU as their stored BC1 / BC3 blocks where the device samples them, instead of being decoded to RGBA8 on the CPU
//! and uploaded at four to eight times the size.
//!
//! AI-assisted (Claude Code). Ported from upstream BL2_ReBased `4ddaf5ef` ("upload PF_DXT1/PF_DXT5 textures natively
//! as GPU BC1/BC3", AI-assisted there with Antigravity / Gemini 4 Neon), the same project under the same MIT licence:
//! the feature request, the block-aligned chain rule ([`bc_mip_chain`]) and the copy layout ([`upload_bc`]) are
//! upstream's. The fork keeps one texture type instead of upstream's second one: the renderer's source returns a
//! `TextureAsset` whose mips hold blocks ([`TextureAsset::blocks`]), and [`upload_texture`] decodes it where the
//! device cannot take the blocks. Decision:
//! `docs/decisions/2026-12/2026-12-09-09-port-upstream-block-compressed-texture-upload-raw-mouse.md`.
//!
//! **What changes on screen:** nothing meant. The hardware decodes the same BC1 / BC3 blocks (the public block
//! format, which `ow_assets::texture::dxt` decodes on the CPU); its interpolation may round palette entries
//! differently from the CPU decoder by a step, UNVERIFIED against BL2's D3D9 renderer either way. The colour space is
//! the fork's own rule (`crate::colour`), the same for both paths.
//!
//! **When:** on every adapter that offers `TEXTURE_COMPRESSION_BC`, except a software (CPU) adapter: llvmpipe decodes
//! blocks on every sample, and on this lane's machine its Sanctuary frames took 579 ms against 500 ms with RGBA8
//! (decision file). `OW_TEXTURE_BC=0` in the environment turns block compression off everywhere (the RGBA8 path for
//! every texture), as a way round a driver that samples blocks wrongly; `OW_TEXTURE_BC=1` turns it on for a software
//! adapter too.

use ow_assets::texture::{CompressedFormat, TextureAsset};

/// The device features to request for block-compressed textures: `TEXTURE_COMPRESSION_BC` where the adapter offers
/// it and [`wants_bc`] says so, else none.
pub fn bc_features(adapter: &wgpu::Adapter) -> wgpu::Features {
    let setting = std::env::var("OW_TEXTURE_BC").ok();
    let software = adapter.get_info().device_type == wgpu::DeviceType::Cpu;
    if wants_bc(setting.as_deref(), software) && adapter.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
        wgpu::Features::TEXTURE_COMPRESSION_BC
    } else {
        wgpu::Features::empty()
    }
}

/// Whether to ask for block compression, given the `OW_TEXTURE_BC` setting and whether the adapter is software:
/// `0` never, `1` always, otherwise on a hardware adapter only.
pub fn wants_bc(setting: Option<&str>, software: bool) -> bool {
    match setting.map(str::trim) {
        Some("0") => false,
        Some("1") => true,
        _ => !software,
    }
}

/// Whether `device` was opened with block-compressed textures.
pub fn device_takes_bc(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
}

/// The mips of a texture holding blocks that the GPU can take as one BC chain (upstream's rule): the first mip that
/// fits `max_dimension`, which must be a whole number of 4x4 blocks (wgpu's rule for a block-compressed texture's
/// size), then each following mip that halves it (to at least 1), each with exactly its block count's bytes. Empty
/// for a texture holding pixels, or when the first fitting mip is not block-aligned or not whole (the RGBA8 path).
pub fn bc_mip_chain(texture: &TextureAsset, max_dimension: u32) -> Vec<usize> {
    let Some(format) = texture.blocks else {
        return Vec::new();
    };
    let mut chain = Vec::new();
    let mut expect: Option<(u32, u32)> = None;
    for (i, mip) in texture.mips.iter().enumerate() {
        let size = (mip.width, mip.height);
        match expect {
            None if size.0 <= max_dimension && size.1 <= max_dimension => {
                if size.0 % 4 != 0 || size.1 % 4 != 0 {
                    return Vec::new();
                }
            }
            None => continue,
            Some(e) if e == size => {}
            Some(_) => break,
        }
        if format.expected_bytes(size.0, size.1) != Ok(mip.blocks.len()) {
            if chain.is_empty() {
                return Vec::new();
            }
            break;
        }
        chain.push(i);
        if size == (1, 1) {
            break;
        }
        expect = Some(((size.0 / 2).max(1), (size.1 / 2).max(1)));
    }
    chain
}

/// The wgpu format of `format`'s blocks, sRGB or linear.
pub fn wgpu_format(format: CompressedFormat, srgb: bool) -> wgpu::TextureFormat {
    match (format, srgb) {
        (CompressedFormat::Bc3, true) => wgpu::TextureFormat::Bc3RgbaUnormSrgb,
        (CompressedFormat::Bc3, false) => wgpu::TextureFormat::Bc3RgbaUnorm,
        (_, true) => wgpu::TextureFormat::Bc1RgbaUnormSrgb,
        (_, false) => wgpu::TextureFormat::Bc1RgbaUnorm,
    }
}

/// The bytes per row and rows of a `width` x `height` mip of `block_bytes`-byte blocks, and the copy extent: the mip
/// rounded up to whole blocks (a 2x2 or 1x1 mip is copied as one 4x4 block, wgpu's physical size).
pub fn copy_layout(width: u32, height: u32, block_bytes: u32) -> (u32, u32, (u32, u32)) {
    let (bx, by) = (width.div_ceil(4), height.div_ceil(4));
    (bx * block_bytes, by, (bx * 4, by * 4))
}

/// A BC1 or BC3 texture with the given mip levels (largest first; the first a whole number of blocks).
pub fn upload_bc(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: CompressedFormat,
    srgb: bool,
    levels: &[(u32, u32, &[u8])],
) -> wgpu::Texture {
    let (width, height) = levels.first().map_or((4, 4), |l| (l.0, l.1));
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("bc texture"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: u32::try_from(levels.len().max(1)).unwrap_or(1),
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu_format(format, srgb),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let block_bytes = u32::try_from(format.block_bytes()).unwrap_or(16);
    for (level, &(w, h, blocks)) in levels.iter().enumerate() {
        let (row, rows, (cw, ch)) = copy_layout(w, h, block_bytes);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: u32::try_from(level).unwrap_or(0),
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            blocks,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) },
            wgpu::Extent3d { width: cw, height: ch, depth_or_array_layers: 1 },
        );
    }
    texture
}

/// What [`upload_texture`] made.
pub struct Uploaded {
    pub texture: wgpu::Texture,
    /// Bytes written to the GPU.
    pub bytes: u64,
    /// Whether it went up as BC blocks.
    pub bc: bool,
    /// Whether the top uploaded mip has no pixel with alpha below 255.
    pub opaque: bool,
}

/// Uploads `texture` in its colour space `srgb`: as BC blocks when it holds them, the device takes them and
/// [`bc_mip_chain`] finds a chain; else decoded (where it holds blocks) and as RGBA8 over the renderer's
/// [`super::mip_chain`]. `None` when no mip fits the device or the blocks do not decode.
pub fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &TextureAsset,
    srgb: bool,
    max_dimension: u32,
) -> Option<Uploaded> {
    if let Some(format) = texture.blocks.filter(|_| device_takes_bc(device)) {
        let chain = bc_mip_chain(texture, max_dimension);
        if let Some(&first) = chain.first() {
            let levels: Vec<(u32, u32, &[u8])> = chain
                .iter()
                .map(|&i| (texture.mips[i].width, texture.mips[i].height, texture.mips[i].blocks.as_slice()))
                .collect();
            let opaque = !texture.mip_has_alpha_below_255(first)?.ok()?;
            return Some(Uploaded {
                texture: upload_bc(device, queue, format, srgb, &levels),
                bytes: levels.iter().map(|l| l.2.len() as u64).sum(),
                bc: true,
                opaque,
            });
        }
    }
    let decoded;
    let texture = if texture.blocks.is_some() {
        decoded = texture.clone().decode_blocks().ok()?;
        &decoded
    } else {
        texture
    };
    let chain = super::mip_chain(texture, max_dimension);
    let &first = chain.first()?;
    let levels: Vec<(u32, u32, &[u8])> = chain
        .iter()
        .map(|&i| (texture.mips[i].width, texture.mips[i].height, texture.mips[i].rgba.as_slice()))
        .collect();
    Some(Uploaded {
        texture: super::upload_rgba(device, queue, &levels, srgb),
        bytes: levels.iter().map(|l| l.2.len() as u64).sum(),
        bc: false,
        opaque: texture.mips[first].rgba.chunks_exact(4).all(|p| p[3] == 255),
    })
}

/// `texture` with its blocks decoded, for a reader of pixels; the error names `path`.
pub fn decoded(path: &str, texture: TextureAsset) -> Result<TextureAsset, String> {
    texture.decode_blocks().map_err(|e| format!("{path}: {e}"))
}

#[cfg(test)]
mod tests;
