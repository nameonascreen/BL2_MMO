//! Owner: lane W2-ASSETS. Texture reads: the port of `assets::readTexture` and its pixel decoders (`src/assets.cpp`):
//! `Texture2D` and `TerrainWeightMapTexture` exports in PF_DXT1, PF_DXT5, PF_A8R8G8B8 or PF_G8, their serialized mip
//! records, inline or TFC-streamed bulk data, LZO-compressed bulk through `ow_container::decode_package`, and the
//! decode to RGBA8.
//!
//! Lane V0-TEXFMT adds [`read_texture_with`] and [`Missing`]: a reader that leaves out a streamed mip whose texture
//! cache bytes cannot be had (the cache file absent, say) and keeps the mips it could read, listing the rest in
//! [`TextureAsset::unavailable`]; and [`format_tag`] for a census. The strict readers keep the C++ behaviour.
//!
//! This file also holds what `mesh.rs` shares with it: [`AssetError`] and the bounds-checked readers the C++ file
//! keeps in its anonymous namespace (`count`, `real`, `u16`, `bulkArraySkip`, `write`).
//!
//! The layout comes from the C++ reader, which recovered it from the packages and checked it with structural
//! oracles; nothing here is re-derived (AGENTS.md rule 4). Every C++ check is present, in the C++ order, with the
//! C++ message (the CLI prints `Display`), and none is loosened (rule 5). Which pixels the game's renderer shows for
//! these bytes is UNVERIFIED: the decoders reproduce the C++ importer, not the game.

use std::fmt;
use std::path::Path;

use ow_container::ContainerError;
use ow_package::package::{Package, PackageError};
use ow_package::props::{self, ArrayTyper, PropError};
use ow_package::reader::{ReadError, Reader};
use ow_package::tables::read_name;

use crate::png;
use crate::tfc::TfcStore;

/// Why an asset could not be read or written. `Display` gives the C++ exception text, which the CLI prints after
/// `ow-package: `. The wrapped reader, package, property and container errors print their own text and pass their
/// causes on through `source()`.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    Read(ReadError),
    Package(PackageError),
    Props(PropError),
    /// A compressed bulk payload that does not decode. The C++ prints its container decoder's own message here; the
    /// Rust container's texts differ from those (they are W1-LZO's), so this line's stderr differs from the C++.
    Container(ContainerError),
    /// "zero asset array stride"
    ZeroStride,
    /// "negative asset array count"
    NegativeCount,
    /// "asset array exceeds payload"
    ArrayPastPayload,
    /// "invalid bulk array stride"
    BulkArrayStride,
    /// "non-finite asset coordinate"
    NonFiniteCoordinate,
    /// "non-finite half UV"
    NonFiniteHalf,
    /// "cannot open asset output"
    OpenOutput,
    /// "asset output write failed"
    WriteOutput,
    /// The `--all-mips` directory could not be created. The C++ prints the `std::filesystem_error` text of its
    /// runtime here, which this text does not reproduce (UNVERIFIED wording, no test asserts it).
    CreateMipDirectory,
    /// "invalid PNG dimensions"
    PngDimensions,
    /// "PNG pixel buffer size mismatch"
    PngBufferSize,
    /// "invalid texture dimensions or exceeds 256 MiB decoded limit"
    TextureDimensions,
    /// "A8R8G8B8 mip byte count mismatch"
    ArgbSize,
    /// "G8 mip byte count mismatch"
    G8Size,
    /// "DXT mip byte count mismatch"
    DxtSize,
    /// "negative texture property size"
    NegativePropertySize,
    /// "texture property exceeds its payload"
    PropertyPastPayload,
    /// "export is not Texture2D or TerrainWeightMapTexture"
    NotTexture,
    /// "texture importer supports PF_DXT1/PF_DXT5/PF_A8R8G8B8/PF_G8"
    UnsupportedFormat,
    /// "TerrainWeightMapTexture importer supports PF_G8 only"
    TerrainFormat,
    /// "invalid texture mip count"
    MipCount,
    /// "unsupported texture bulk codec/flags"
    BulkFlags,
    /// "invalid texture mip dimensions"
    MipDimensions,
    /// "inline texture mip exceeds export payload"
    InlineMipPastPayload,
    /// "texture bulk decoded size mismatch"
    DecodedSize,
    /// "texture mip compressed data exceeds importer limit"
    CompressedLimit,
    /// "texture mip decoded data exceeds importer limit"
    DecodedLimit,
    /// "no resident texture mip"
    NoResidentMip,
    /// "selected texture mip is unavailable"
    MipUnavailable,
    /// "invalid/missing TFC cache name"
    TfcName,
    /// "cannot open texture cache"
    TfcOpen,
    /// "TFC mip exceeds cache"
    TfcRange,
    /// "TFC mip too large"
    TfcTooLarge,
    /// "TFC read failed"
    TfcRead,
    /// "export is not StaticMesh"
    NotStaticMesh,
    /// "source mesh LOD data unsupported"
    SourceLod,
    /// "invalid mesh LOD count"
    LodCount,
    /// "PS3 mesh section unsupported"
    Ps3Section,
    /// "invalid position stream"
    PositionStream,
    /// "invalid position bulk stride"
    PositionBulkStride,
    /// "position count mismatch"
    PositionCount,
    /// "invalid UV stream"
    UvStream,
    /// "UV bulk stride mismatch"
    UvBulkStride,
    /// "UV bulk count mismatch"
    UvBulkCount,
    /// "invalid color stream"
    ColorStream,
    /// "color bulk stride mismatch"
    ColorBulkStride,
    /// "color bulk count mismatch"
    ColorBulkCount,
    /// "LOD vertex count mismatch"
    LodVertexCount,
    /// "unsupported mesh index width"
    IndexWidth,
    /// "non-triangle index count"
    NonTriangle,
    /// "mesh index out of range"
    IndexRange,
    /// "invalid mesh section range"
    SectionRange,
    /// "selected mesh LOD is unavailable"
    LodUnavailable,
    /// "mesh vertex has no UV set"
    NoUvSet,
    /// "export is not LightMapTexture2D or ShadowMapTexture2D" ([`read_lighting_texture`]; no C++ counterpart)
    NotLightingTexture,
    /// "lighting texture payload does not end where its class's trailer does" ([`read_lighting_texture`])
    LightingTrailer,
    /// Lane V2-WATER: "export is not TextureCube" ([`texture_cube_faces`]; no C++ counterpart)
    NotTextureCube,
    /// Lane V2-WATER: "TextureCube face tag missing or null" ([`texture_cube_faces`])
    CubeFace,
    /// Lane V2-WATER: "TextureCube faces differ in size or format, or are not square" ([`check_cube_faces`])
    CubeFaceShape,
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use AssetError as E;
        let text = match self {
            E::Read(e) => return e.fmt(f),
            E::Package(e) => return e.fmt(f),
            E::Props(e) => return e.fmt(f),
            E::Container(e) => return e.fmt(f),
            E::ZeroStride => "zero asset array stride",
            E::NegativeCount => "negative asset array count",
            E::ArrayPastPayload => "asset array exceeds payload",
            E::BulkArrayStride => "invalid bulk array stride",
            E::NonFiniteCoordinate => "non-finite asset coordinate",
            E::NonFiniteHalf => "non-finite half UV",
            E::OpenOutput => "cannot open asset output",
            E::WriteOutput => "asset output write failed",
            E::CreateMipDirectory => "cannot create the all-mips directory",
            E::PngDimensions => "invalid PNG dimensions",
            E::PngBufferSize => "PNG pixel buffer size mismatch",
            E::TextureDimensions => "invalid texture dimensions or exceeds 256 MiB decoded limit",
            E::ArgbSize => "A8R8G8B8 mip byte count mismatch",
            E::G8Size => "G8 mip byte count mismatch",
            E::DxtSize => "DXT mip byte count mismatch",
            E::NegativePropertySize => "negative texture property size",
            E::PropertyPastPayload => "texture property exceeds its payload",
            E::NotTexture => "export is not Texture2D or TerrainWeightMapTexture",
            E::UnsupportedFormat => "texture importer supports PF_DXT1/PF_DXT5/PF_A8R8G8B8/PF_G8",
            E::TerrainFormat => "TerrainWeightMapTexture importer supports PF_G8 only",
            E::MipCount => "invalid texture mip count",
            E::BulkFlags => "unsupported texture bulk codec/flags",
            E::MipDimensions => "invalid texture mip dimensions",
            E::InlineMipPastPayload => "inline texture mip exceeds export payload",
            E::DecodedSize => "texture bulk decoded size mismatch",
            E::CompressedLimit => "texture mip compressed data exceeds importer limit",
            E::DecodedLimit => "texture mip decoded data exceeds importer limit",
            E::NoResidentMip => "no resident texture mip",
            E::MipUnavailable => "selected texture mip is unavailable",
            E::TfcName => "invalid/missing TFC cache name",
            E::TfcOpen => "cannot open texture cache",
            E::TfcRange => "TFC mip exceeds cache",
            E::TfcTooLarge => "TFC mip too large",
            E::TfcRead => "TFC read failed",
            E::NotStaticMesh => "export is not StaticMesh",
            E::SourceLod => "source mesh LOD data unsupported",
            E::LodCount => "invalid mesh LOD count",
            E::Ps3Section => "PS3 mesh section unsupported",
            E::PositionStream => "invalid position stream",
            E::PositionBulkStride => "invalid position bulk stride",
            E::PositionCount => "position count mismatch",
            E::UvStream => "invalid UV stream",
            E::UvBulkStride => "UV bulk stride mismatch",
            E::UvBulkCount => "UV bulk count mismatch",
            E::ColorStream => "invalid color stream",
            E::ColorBulkStride => "color bulk stride mismatch",
            E::ColorBulkCount => "color bulk count mismatch",
            E::LodVertexCount => "LOD vertex count mismatch",
            E::IndexWidth => "unsupported mesh index width",
            E::NonTriangle => "non-triangle index count",
            E::IndexRange => "mesh index out of range",
            E::SectionRange => "invalid mesh section range",
            E::LodUnavailable => "selected mesh LOD is unavailable",
            E::NoUvSet => "mesh vertex has no UV set",
            E::NotLightingTexture => "export is not LightMapTexture2D or ShadowMapTexture2D",
            E::LightingTrailer => {
                "lighting texture payload does not end where its class's trailer does"
            }
            E::NotTextureCube => "export is not TextureCube",
            E::CubeFace => "TextureCube face tag missing or null",
            E::CubeFaceShape => "TextureCube faces differ in size or format, or are not square",
        };
        f.write_str(text)
    }
}

impl std::error::Error for AssetError {
    /// The wrapped error prints its own text as this error's text, so its cause (if any) is this error's cause.
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AssetError::Package(e) => e.source(),
            AssetError::Props(e) => e.source(),
            AssetError::Container(e) => e.source(),
            _ => None,
        }
    }
}

impl From<ReadError> for AssetError {
    fn from(e: ReadError) -> Self {
        AssetError::Read(e)
    }
}

impl From<PackageError> for AssetError {
    fn from(e: PackageError) -> Self {
        AssetError::Package(e)
    }
}

impl From<PropError> for AssetError {
    fn from(e: PropError) -> Self {
        AssetError::Props(e)
    }
}

impl From<ContainerError> for AssetError {
    fn from(e: ContainerError) -> Self {
        AssetError::Container(e)
    }
}

/// Fails with `error` unless `condition` holds (the C++ `check`).
pub(crate) fn check(condition: bool, error: AssetError) -> Result<(), AssetError> {
    if condition { Ok(()) } else { Err(error) }
}

/// One byte at the cursor (C++ `takeByte`).
pub(crate) fn take_byte(r: &mut Reader<'_>) -> Result<u8, AssetError> {
    Ok(r.take(1)?[0])
}

/// A little-endian `u16` at the cursor (C++ `u16`).
pub(crate) fn read_u16(r: &mut Reader<'_>) -> Result<u16, AssetError> {
    let b = r.take(2)?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

/// A finite `f32` at the cursor (C++ `real`).
pub(crate) fn real(r: &mut Reader<'_>) -> Result<f32, AssetError> {
    let value = f32::from_bits(r.u32()?);
    check(value.is_finite(), AssetError::NonFiniteCoordinate)?;
    Ok(value)
}

/// An `i32` element count whose `stride`-byte elements fit between the cursor and the reader's end (C++ `count`).
pub(crate) fn count(r: &mut Reader<'_>, stride: usize) -> Result<usize, AssetError> {
    check(stride != 0, AssetError::ZeroStride)?;
    let number = r.i32()?;
    check(number >= 0, AssetError::NegativeCount)?;
    let number = number as usize;
    let end = r.bytes().len().min(r.limit());
    check(
        r.pos() <= end && number <= (end - r.pos()) / stride,
        AssetError::ArrayPastPayload,
    )?;
    Ok(number)
}

/// Skips a bulk array: an element size of 1 to 1024 bytes, then a [`count`] of elements (C++ `bulkArraySkip`).
pub(crate) fn bulk_array_skip(r: &mut Reader<'_>) -> Result<(), AssetError> {
    let stride = r.u32()? as usize;
    check(stride > 0 && stride <= 1024, AssetError::BulkArrayStride)?;
    let number = count(r, stride)?;
    r.skip(number * stride)?;
    Ok(())
}

/// Writes `bytes` to `path`, created or truncated (C++ `write`, a binary-mode `ofstream`).
pub(crate) fn write_output(path: &Path, bytes: &[u8]) -> Result<(), AssetError> {
    use std::io::Write as _;
    let mut file = std::fs::File::create(path).map_err(|_| AssetError::OpenOutput)?;
    file.write_all(bytes).map_err(|_| AssetError::WriteOutput)?;
    file.flush().map_err(|_| AssetError::WriteOutput)
}

/// The tag walk of `Package::properties` that the C++ readers run before the native data, for its checks and its
/// end: the range checks, the export's path, then the walk with `typer`. Returns the absolute position after the
/// `None` tag and the payload's end.
pub(crate) fn walk_properties(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
) -> Result<(usize, usize), AssetError> {
    let (_, object_end) = props::property_range(package, index, property_offset)?;
    package.path_of(index)?;
    let walked = props::read_tagged(package, index, property_offset, typer)?;
    let base = package.object(index)?.offset as usize;
    Ok((base + walked.end, object_end))
}

/// The class name of export or import `index` (the class object's name; empty for a class itself), as the C++
/// readers compare it.
pub(crate) fn class_name(package: &Package, index: i32) -> Result<String, AssetError> {
    let object = package.object(index)?;
    if object.class == 0 {
        return Ok(String::new());
    }
    Ok(package.object(object.class)?.name.clone())
}

/// The pixel formats the importer decodes.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Dxt1,
    Dxt5,
    A8R8G8B8,
    G8,
}

impl PixelFormat {
    fn parse(name: &str) -> Option<PixelFormat> {
        Some(match name {
            "PF_DXT1" => PixelFormat::Dxt1,
            "PF_DXT5" => PixelFormat::Dxt5,
            "PF_A8R8G8B8" => PixelFormat::A8R8G8B8,
            "PF_G8" => PixelFormat::G8,
            _ => return None,
        })
    }

    /// The `EPixelFormat` name the package stores.
    pub fn name(self) -> &'static str {
        match self {
            PixelFormat::Dxt1 => "PF_DXT1",
            PixelFormat::Dxt5 => "PF_DXT5",
            PixelFormat::A8R8G8B8 => "PF_A8R8G8B8",
            PixelFormat::G8 => "PF_G8",
        }
    }
}

/// Bulk data flags of a mip record: streamed from a TFC file.
pub const BULK_STREAMED: u32 = 1;
/// Bulk data flag: LZO-compressed (decoded as a package container).
pub const BULK_COMPRESSED: u32 = 16;
/// Bulk data flag: no data stored (the mip is skipped).
pub const BULK_UNUSED: u32 = 32;
/// Every flag the importer accepts (8 is accepted and has no effect, as in the C++).
const BULK_KNOWN: u32 = 1 | 8 | 16 | 32;

/// One decoded mip. Not kept yet: the raw DXT block bytes (for a BC1/BC3 upload); fields may be added.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureMip {
    /// The mip's position among the serialized records.
    pub index: usize,
    pub flags: u32,
    pub decoded_bytes: u32,
    pub stored_bytes: u32,
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    /// `width * height` pixels, 4 bytes each, R, G, B, A, rows top first. Empty when the texture was read with its
    /// blocks kept ([`TextureAsset::blocks`] is `Some`).
    pub rgba: Vec<u8>,
    /// Lane R8-UPRENDER (from upstream BL2_ReBased `4ddaf5ef`): the mip's stored BC1 or BC3 blocks, as the package
    /// holds them, when the texture was read with its blocks kept ([`read_texture_blocks`]); empty otherwise.
    pub blocks: Vec<u8>,
}

impl TextureMip {
    /// Whether the mip's bytes came from a TFC file.
    pub fn streamed(&self) -> bool {
        self.flags & BULK_STREAMED != 0
    }
}

/// A texture export with its resident mips. Fields may be added (non-exhaustive) as the host needs them.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextureAsset {
    pub path: String,
    pub format: PixelFormat,
    /// The `TextureFileCacheName` property (empty when absent).
    pub cache_name: String,
    pub serialized_mip_count: usize,
    /// The mips with data, in serialized order (records flagged unused or with no decoded bytes are left out).
    pub mips: Vec<TextureMip>,
    // Lane V0-COLOUR hook (decision `2026-12-06-*-colour-pipeline-*`): the tags the host's colour pipeline
    // (`ow-host` `colour.rs`) decides a texture's decode space from, as serialized; `None` where the tag is absent
    // (the class default applies, which this reader does not resolve).
    /// The export's class name (`Texture2D`, `LightMapTexture2D`, `ShadowMapTexture2D`, `TerrainWeightMapTexture`).
    pub class: String,
    /// The `SRGB` tag.
    pub srgb: Option<bool>,
    /// The `CompressionSettings` tag's enum value name (`TC_Normalmap`, say).
    pub compression: Option<String>,
    /// The `LODGroup` tag's enum value name (`TEXTUREGROUP_WorldNormalMap`, say).
    pub lod_group: Option<String>,
    /// Lane V0-TEXFMT: the mips with data whose stored bytes could not be had, in serialized order, each with why.
    /// Always empty from the strict readers ([`read_texture`], [`read_lighting_texture`]), which fail instead; the
    /// [`Missing::Skip`] readers keep the mips they could read and list the rest here.
    pub unavailable: Vec<UnavailableMip>,
    /// Lane R8-UPRENDER: `Some` when the mips hold their stored blocks ([`TextureMip::blocks`]) instead of decoded
    /// pixels: a PF_DXT1 or PF_DXT5 texture read by [`read_texture_blocks`] or [`read_lighting_texture_blocks`].
    /// [`TextureAsset::decode_blocks`] turns such a texture into the one the ordinary readers give.
    pub blocks: Option<CompressedFormat>,
}

impl TextureAsset {
    /// Lane R8-UPRENDER: this texture with every mip decoded to RGBA8, as [`read_texture`] would have decoded it (the
    /// same [`dxt`] decoder and limits). A texture whose mips already hold pixels comes back as it is.
    pub fn decode_blocks(mut self) -> Result<TextureAsset, AssetError> {
        let Some(format) = self.blocks else {
            return Ok(self);
        };
        let mut total_decoded = 0usize;
        for mip in &mut self.mips {
            let rgba = dxt(&mip.blocks, mip.width, mip.height, format == CompressedFormat::Bc3)?;
            check(
                rgba.len() <= 512 * MIB && total_decoded <= 512 * MIB - rgba.len(),
                AssetError::DecodedLimit,
            )?;
            total_decoded += rgba.len();
            mip.rgba = rgba;
            mip.blocks = Vec::new();
        }
        self.blocks = None;
        Ok(self)
    }

    /// Lane R8-UPRENDER: whether mip `mip` has a pixel whose alpha is below 255, read from its pixels or, for a
    /// texture holding blocks, from the blocks without decoding them ([`bc1_has_alpha_below_255`],
    /// [`bc3_has_alpha_below_255`]). `None` for a mip the texture does not have.
    pub fn mip_has_alpha_below_255(&self, mip: usize) -> Option<Result<bool, AssetError>> {
        let m = self.mips.get(mip)?;
        Some(match self.blocks {
            Some(CompressedFormat::Bc1) => bc1_has_alpha_below_255(&m.blocks, m.width, m.height),
            Some(CompressedFormat::Bc3) => bc3_has_alpha_below_255(&m.blocks, m.width, m.height),
            None => Ok(m.rgba.chunks_exact(4).any(|p| p[3] != 255)),
        })
    }
    /// Whether the first mip with data (the largest the texture serializes) is among [`TextureAsset::mips`], that is,
    /// the texture decoded at its full resolution.
    pub fn has_top_mip(&self) -> bool {
        match (self.mips.first(), self.unavailable.first()) {
            (Some(m), Some(u)) => m.index < u.index,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

/// Lane R8-UPRENDER (from upstream BL2_ReBased `4ddaf5ef`, the same project under the same MIT licence): the block
/// formats a GPU with block-compression support samples directly. The block layouts are the public BC1 / BC3 (DXT1 /
/// DXT5) specification that [`dxt`] already decodes.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressedFormat {
    /// PF_DXT1: 8 bytes per 4x4 block.
    Bc1,
    /// PF_DXT5: 16 bytes per 4x4 block.
    Bc3,
}

impl CompressedFormat {
    /// The block format of a pixel format, `None` for the uncompressed ones.
    pub fn of(format: PixelFormat) -> Option<CompressedFormat> {
        match format {
            PixelFormat::Dxt1 => Some(CompressedFormat::Bc1),
            PixelFormat::Dxt5 => Some(CompressedFormat::Bc3),
            PixelFormat::A8R8G8B8 | PixelFormat::G8 => None,
        }
    }

    /// Bytes per 4x4 block.
    pub fn block_bytes(self) -> usize {
        match self {
            CompressedFormat::Bc1 => 8,
            CompressedFormat::Bc3 => 16,
        }
    }

    /// The block bytes of a `width` x `height` mip (`ceil(w/4) * ceil(h/4)` blocks), after the importer's dimension
    /// check.
    pub fn expected_bytes(self, width: u32, height: u32) -> Result<usize, AssetError> {
        texture_dimensions(width, height)?;
        Ok(width.div_ceil(4) as usize * height.div_ceil(4) as usize * self.block_bytes())
    }
}

/// Lane V0-TEXFMT: a mip record with data whose stored bytes could not be had (see [`Missing::Skip`]).
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnavailableMip {
    /// The mip's position among the serialized records.
    pub index: usize,
    pub flags: u32,
    pub width: u32,
    pub height: u32,
    /// The texture cache the record names (empty for an inline record).
    pub cache_name: String,
    /// Why: one of the TFC errors ([`AssetError::TfcOpen`] when the cache file is not in the install, say).
    pub reason: AssetError,
}

/// Lane V0-TEXFMT: what a reader does with a streamed mip whose cache bytes cannot be had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// Fail the whole texture with the TFC error (the C++ importer's behaviour; [`read_texture`]).
    Fail,
    /// Leave the mip out, list it in [`TextureAsset::unavailable`], and keep the mips that could be read; the read
    /// still fails ([`AssetError::NoResidentMip`]) when none could. Only the errors of getting the cache bytes are
    /// skipped (the cache name refused, the file missing, the range outside it, the read failing, too large): a
    /// payload that was had and does not decode still fails the texture, as it means the layout was misread.
    Skip,
}

/// Whether `e` is an error of getting a streamed mip's cache bytes (the ones [`Missing::Skip`] skips).
fn is_cache_error(e: &AssetError) -> bool {
    matches!(
        e,
        AssetError::TfcName
            | AssetError::TfcOpen
            | AssetError::TfcRange
            | AssetError::TfcTooLarge
            | AssetError::TfcRead
    )
}

/// The tags [`texture_properties`] reads.
#[derive(Default)]
struct TextureTags {
    format: String,
    cache: String,
    srgb: Option<bool>,
    compression: Option<String>,
    lod_group: Option<String>,
}

/// A serialized mip record before its data is read.
struct MipRecord {
    index: usize,
    flags: u32,
    decoded_bytes: u32,
    stored_bytes: u32,
    offset: u32,
    width: u32,
    height: u32,
    inline_at: usize,
}

const MIB: usize = 1024 * 1024;

/// Reads texture export `index`: its tags from `property_offset` (walked with `typer` first, as the C++ does), its
/// mip records, and the data of every resident mip, from the package or from the TFC files under `tfc_root`.
pub fn read_texture(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
) -> Result<TextureAsset, AssetError> {
    let class = class_name(package, index)?;
    check(
        class == "Texture2D" || class == "TerrainWeightMapTexture",
        AssetError::NotTexture,
    )?;
    read_mips(
        package,
        index,
        property_offset,
        typer,
        tfc_root,
        &class,
        None,
        Missing::Fail,
        false,
    )
}

/// Lane V0-TEXFMT: [`read_texture`] with a choice of what a streamed mip whose cache bytes cannot be had does
/// ([`Missing`]). With [`Missing::Fail`] it is [`read_texture`].
pub fn read_texture_with(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
    missing: Missing,
) -> Result<TextureAsset, AssetError> {
    let class = class_name(package, index)?;
    check(
        class == "Texture2D" || class == "TerrainWeightMapTexture",
        AssetError::NotTexture,
    )?;
    read_mips(
        package,
        index,
        property_offset,
        typer,
        tfc_root,
        &class,
        None,
        missing,
        false,
    )
}

/// Lane R8-UPRENDER (from upstream BL2_ReBased `4ddaf5ef`): [`read_texture_with`] that keeps a PF_DXT1 or PF_DXT5
/// texture's mips as their stored BC1 / BC3 blocks ([`TextureAsset::blocks`]) instead of decoding them, for a GPU
/// that samples blocks. Every check of [`read_texture_with`] runs, in the same order, including the decoded-size
/// limit on the pixels the blocks stand for; the other formats decode as usual.
pub fn read_texture_blocks(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
    missing: Missing,
) -> Result<TextureAsset, AssetError> {
    let class = class_name(package, index)?;
    check(
        class == "Texture2D" || class == "TerrainWeightMapTexture",
        AssetError::NotTexture,
    )?;
    read_mips(
        package,
        index,
        property_offset,
        typer,
        tfc_root,
        &class,
        None,
        missing,
        true,
    )
}

/// Bytes after the mip records of a `Texture2D` or `ShadowMapTexture2D` export (lane H9-LIGHTMAPS census of the
/// installed Sanctuary levels: all 945 `Texture2D` and 65 `ShadowMapTexture2D` exports whose records parsed). What
/// the bytes hold is not read.
pub const TEXTURE_TRAILER: usize = 36;
/// Bytes after the mip records of a `LightMapTexture2D` export: the `Texture2D` trailer and one more 32-bit word
/// (all 136 in the same census; UNVERIFIED as the word's meaning, which is not read).
pub const LIGHTMAP_TRAILER: usize = TEXTURE_TRAILER + 4;

/// Reads a `LightMapTexture2D` or `ShadowMapTexture2D` export (lane H9-LIGHTMAPS; the C++ reader has no
/// counterpart and [`read_texture`] still refuses them). The tags, mip records and mip data read as a `Texture2D`'s;
/// the payload must then end exactly [`LIGHTMAP_TRAILER`] or [`TEXTURE_TRAILER`] bytes after the records, the
/// structural oracle the layout was checked with.
pub fn read_lighting_texture(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
) -> Result<TextureAsset, AssetError> {
    let class = class_name(package, index)?;
    let trailer = match class.as_str() {
        "LightMapTexture2D" => LIGHTMAP_TRAILER,
        "ShadowMapTexture2D" => TEXTURE_TRAILER,
        _ => return Err(AssetError::NotLightingTexture),
    };
    read_mips(
        package,
        index,
        property_offset,
        typer,
        tfc_root,
        &class,
        Some(trailer),
        Missing::Fail,
        false,
    )
}

/// Lane R8-UPRENDER: [`read_lighting_texture`] that keeps PF_DXT1 / PF_DXT5 mips as their blocks, as
/// [`read_texture_blocks`] does.
pub fn read_lighting_texture_blocks(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
) -> Result<TextureAsset, AssetError> {
    let class = class_name(package, index)?;
    let trailer = match class.as_str() {
        "LightMapTexture2D" => LIGHTMAP_TRAILER,
        "ShadowMapTexture2D" => TEXTURE_TRAILER,
        _ => return Err(AssetError::NotLightingTexture),
    };
    read_mips(
        package,
        index,
        property_offset,
        typer,
        tfc_root,
        &class,
        Some(trailer),
        Missing::Fail,
        true,
    )
}

/// The tags, mip records and resident mips of texture export `index` of class `class`; with `trailer`, the payload
/// must end that many bytes after the records. `missing` says what a streamed mip whose cache bytes cannot be had
/// does. With `keep_blocks` (lane R8-UPRENDER) a PF_DXT1 / PF_DXT5 mip keeps its blocks instead of decoding.
#[allow(clippy::too_many_arguments)]
fn read_mips(
    package: &Package,
    index: i32,
    property_offset: usize,
    typer: &dyn ArrayTyper,
    tfc_root: &Path,
    class: &str,
    trailer: Option<usize>,
    missing: Missing,
    keep_blocks: bool,
) -> Result<TextureAsset, AssetError> {
    let (native_at, object_end) = walk_properties(package, index, property_offset, typer)?;
    let mut r = package.reader();
    let tags = texture_properties(package, &mut r, index, property_offset, object_end)?;
    let format = PixelFormat::parse(&tags.format).ok_or(AssetError::UnsupportedFormat)?;
    check(
        class != "TerrainWeightMapTexture" || format == PixelFormat::G8,
        AssetError::TerrainFormat,
    )?;

    r.set_pos(native_at);
    r.set_limit(object_end);
    r.skip(16)?;
    let serialized = count(&mut r, 24)?;
    check(serialized > 0 && serialized <= 64, AssetError::MipCount)?;
    let mut records = Vec::with_capacity(serialized);
    for i in 0..serialized {
        let flags = r.u32()?;
        let decoded_bytes = r.u32()?;
        let stored_bytes = r.u32()?;
        let offset = r.u32()?;
        let inline_at = r.pos();
        check(flags & !BULK_KNOWN == 0, AssetError::BulkFlags)?;
        if flags & BULK_STREAMED == 0 && flags & BULK_UNUSED == 0 {
            r.skip(stored_bytes as usize)?;
        }
        let width = r.u32()?;
        let height = r.u32()?;
        check(width != 0 && height != 0, AssetError::MipDimensions)?;
        records.push(MipRecord {
            index: i,
            flags,
            decoded_bytes,
            stored_bytes,
            offset,
            width,
            height,
            inline_at,
        });
    }
    if let Some(trailer) = trailer {
        check(
            object_end.checked_sub(r.pos()) == Some(trailer),
            AssetError::LightingTrailer,
        )?;
    }

    let mut asset = TextureAsset {
        path: package.path_of(index)?,
        format,
        cache_name: tags.cache,
        serialized_mip_count: serialized,
        mips: Vec::new(),
        class: class.to_string(),
        srgb: tags.srgb,
        compression: tags.compression,
        lod_group: tags.lod_group,
        unavailable: Vec::new(),
        blocks: if keep_blocks { CompressedFormat::of(format) } else { None },
    };
    let tfc = TfcStore::new(tfc_root);
    let mut total_decoded = 0usize;
    for record in &records {
        if record.flags & BULK_UNUSED != 0 || record.decoded_bytes == 0 {
            continue;
        }
        let mut payload = if record.flags & BULK_STREAMED != 0 {
            match tfc.read(&asset.cache_name, record.offset, record.stored_bytes) {
                Ok(bytes) => bytes,
                Err(e) if missing == Missing::Skip && is_cache_error(&e) => {
                    asset.unavailable.push(UnavailableMip {
                        index: record.index,
                        flags: record.flags,
                        width: record.width,
                        height: record.height,
                        cache_name: asset.cache_name.clone(),
                        reason: e,
                    });
                    continue;
                }
                Err(e) => return Err(e),
            }
        } else {
            let stored = record.stored_bytes as usize;
            check(
                record.inline_at <= object_end && stored <= object_end - record.inline_at,
                AssetError::InlineMipPastPayload,
            )?;
            package.data[record.inline_at..record.inline_at + stored].to_vec()
        };
        if record.flags & BULK_COMPRESSED != 0 {
            payload = ow_container::decode_package(&payload)?;
        }
        check(
            payload.len() == record.decoded_bytes as usize,
            AssetError::DecodedSize,
        )?;
        check(payload.len() <= 256 * MIB, AssetError::CompressedLimit)?;
        // Lane R8-UPRENDER: kept blocks pass the size check `dxt` makes, and count the pixels they stand for against
        // the decoded limit, so a kept texture is refused exactly where a decoded one is.
        let (rgba, blocks) = match (format, asset.blocks) {
            (_, Some(kept)) => {
                check(payload.len() == kept.expected_bytes(record.width, record.height)?, AssetError::DxtSize)?;
                (Vec::new(), payload)
            }
            (PixelFormat::G8, None) => (grayscale(&payload, record.width, record.height)?, Vec::new()),
            (PixelFormat::A8R8G8B8, None) => (argb(payload, record.width, record.height)?, Vec::new()),
            (PixelFormat::Dxt1, None) => (dxt(&payload, record.width, record.height, false)?, Vec::new()),
            (PixelFormat::Dxt5, None) => (dxt(&payload, record.width, record.height, true)?, Vec::new()),
        };
        let pixels = if blocks.is_empty() { rgba.len() } else { record.width as usize * record.height as usize * 4 };
        check(
            pixels <= 512 * MIB && total_decoded <= 512 * MIB - pixels,
            AssetError::DecodedLimit,
        )?;
        total_decoded += pixels;
        asset.mips.push(TextureMip {
            index: record.index,
            flags: record.flags,
            decoded_bytes: record.decoded_bytes,
            stored_bytes: record.stored_bytes,
            offset: record.offset,
            width: record.width,
            height: record.height,
            rgba,
            blocks,
        });
    }
    check(!asset.mips.is_empty(), AssetError::NoResidentMip)?;
    Ok(asset)
}

/// Lane V2-WATER: the face tags of a `TextureCube`, in the order the faces are uploaded as the layers of a cube
/// texture (the D3D and wgpu face order: +X, -X, +Y, -Y, +Z, -Z). The names are UE3's public `TextureCube`
/// properties; that BL2's cooked cubes keep their faces there is the packages' evidence ([`texture_cube_faces`]).
pub const CUBE_FACES: [&str; 6] = ["FacePosX", "FaceNegX", "FacePosY", "FaceNegY", "FacePosZ", "FaceNegZ"];

/// Lane V2-WATER: what [`texture_cube_faces`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CubeFaces {
    /// The object reference each [`CUBE_FACES`] tag holds (an export or import of the same package).
    pub faces: [i32; 6],
    /// Bytes of the export after the tag stream's `None` (not read; the census reports them).
    pub trailing: usize,
}

/// Lane V2-WATER: reads `TextureCube` export `index` as its six face references. A cooked cube is read as a
/// tagged object whose [`CUBE_FACES`] object tags each name a `Texture2D` (decoded with [`read_texture_with`]); the
/// cube itself carries no pixel data that this reader decodes. Refused unless the class is `TextureCube` and every
/// face tag is present and non-null (a structural oracle; the census also reports the bytes after the tags, and
/// [`check_cube_faces`] checks the decoded faces).
pub fn texture_cube_faces(package: &Package, index: i32, property_offset: usize) -> Result<CubeFaces, AssetError> {
    check(class_name(package, index)? == "TextureCube", AssetError::NotTextureCube)?;
    let (_, object_end) = props::property_range(package, index, property_offset)?;
    let walked = props::read_tagged(package, index, property_offset, &props::NoArrayTypes)?;
    let base = package.object(index)?.offset as usize;
    let mut faces = [0i32; 6];
    for (slot, name) in faces.iter_mut().zip(CUBE_FACES) {
        *slot = match walked.entries.iter().find(|e| e.name == name).map(|e| &e.value) {
            Some(props::PropValue::Object(r)) if *r != 0 => *r,
            _ => return Err(AssetError::CubeFace),
        };
    }
    Ok(CubeFaces { faces, trailing: object_end.saturating_sub(base + walked.end) })
}

/// Lane V2-WATER: the decoded faces' common shape, the second structural oracle of a cube: six faces, each with a
/// square decoded mip of one size shared by all six (the largest such size), in one pixel format. Returns that size
/// and, per face, the index into its `mips` of the mip of that size.
pub fn check_cube_faces(faces: &[TextureAsset]) -> Result<(u32, [usize; 6]), AssetError> {
    check(faces.len() == 6, AssetError::CubeFaceShape)?;
    check(faces.iter().all(|f| f.format == faces[0].format), AssetError::CubeFaceShape)?;
    let mut sizes: Vec<u32> =
        faces[0].mips.iter().filter(|m| m.width == m.height && !m.rgba.is_empty()).map(|m| m.width).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    for size in sizes {
        let mut picks = [0usize; 6];
        let all = faces.iter().zip(picks.iter_mut()).all(|(f, pick)| {
            match f.mips.iter().position(|m| m.width == size && m.height == size && !m.rgba.is_empty()) {
                Some(i) => {
                    *pick = i;
                    true
                }
                None => false,
            }
        });
        if all {
            return Ok((size, picks));
        }
    }
    Err(AssetError::CubeFaceShape)
}

/// Lane V0-TEXFMT: the `Format` tag of texture export `index` as the package stores it (`PF_DXT1`, say; empty when
/// absent), read by the same tag walk as the readers, for a census that names the format of a texture that did not
/// decode.
pub fn format_tag(
    package: &Package,
    index: i32,
    property_offset: usize,
) -> Result<String, AssetError> {
    let (_, object_end) = props::property_range(package, index, property_offset)?;
    let mut r = package.reader();
    Ok(texture_properties(package, &mut r, index, property_offset, object_end)?.format)
}

/// Writes `mip` as an RGBA PNG (C++ `writeTexturePng`).
pub fn write_texture_png(mip: &TextureMip, output: &Path) -> Result<(), AssetError> {
    let bytes = png::encode(mip.width, mip.height, &mip.rgba)?;
    write_output(output, &bytes)
}

/// The `Format` (ByteProperty) and `TextureFileCacheName` (NameProperty) tags, read by the C++ importer's own
/// second walk of the tag stream (C++ `textureProperties`): each tag is skipped by its size, with the struct or enum
/// name and the bool byte read as the tag header holds them. A later tag of the same name replaces an earlier one.
/// Lane V0-COLOUR adds the `SRGB` bool and the `CompressionSettings` and `LODGroup` enum names from the same walk.
fn texture_properties(
    package: &Package,
    r: &mut Reader<'_>,
    index: i32,
    property_offset: usize,
    object_end: usize,
) -> Result<TextureTags, AssetError> {
    let object = package.object(index)?;
    r.set_pos(object.offset as usize + property_offset);
    r.set_limit(object_end);
    let mut tags = TextureTags::default();
    loop {
        let property = read_name(r, &package.names)?;
        if property == "None" {
            break;
        }
        let ty = read_name(r, &package.names)?;
        let size = r.i32()?;
        check(size >= 0, AssetError::NegativePropertySize)?;
        r.i32()?;
        if ty == "StructProperty" || ty == "ByteProperty" {
            read_name(r, &package.names)?;
        }
        let mut bool_value = None;
        if ty == "BoolProperty" {
            bool_value = Some(r.take(1)?[0] != 0);
        }
        let size = size as usize;
        r.require(size)?;
        let end = r.pos() + size;
        r.set_limit(end);
        if property == "Format" && ty == "ByteProperty" {
            tags.format = read_name(r, &package.names)?;
        }
        if property == "TextureFileCacheName" && ty == "NameProperty" {
            tags.cache = read_name(r, &package.names)?;
        }
        // Lane V0-COLOUR hook: the colour-space tags (an enum ByteProperty holds a name, as `Format` does).
        if property == "SRGB" {
            tags.srgb = bool_value;
        }
        if property == "CompressionSettings" && ty == "ByteProperty" && size == 8 {
            tags.compression = Some(read_name(r, &package.names)?);
        }
        if property == "LODGroup" && ty == "ByteProperty" && size == 8 {
            tags.lod_group = Some(read_name(r, &package.names)?);
        }
        check(r.pos() <= end, AssetError::PropertyPastPayload)?;
        r.set_pos(end);
        r.set_limit(object_end);
    }
    Ok(tags)
}

/// The importer's size bound: 1 to 16384 pixels each way and at most 64 Mi pixels (C++ `textureDimensions`).
fn texture_dimensions(width: u32, height: u32) -> Result<(), AssetError> {
    check(
        width != 0
            && height != 0
            && width <= 16384
            && height <= 16384
            && u64::from(width) * u64::from(height) <= 64 * 1024 * 1024,
        AssetError::TextureDimensions,
    )
}

/// PF_A8R8G8B8: little-endian words store B, G, R, A; the PNG wants R, G, B, A (C++ `argb`).
pub fn argb(mut data: Vec<u8>, width: u32, height: u32) -> Result<Vec<u8>, AssetError> {
    texture_dimensions(width, height)?;
    check(
        data.len() == width as usize * height as usize * 4,
        AssetError::ArgbSize,
    )?;
    for pixel in data.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Ok(data)
}

/// PF_G8: each byte is R, G and B, alpha 255 (C++ `grayscale`).
pub fn grayscale(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, AssetError> {
    texture_dimensions(width, height)?;
    check(
        data.len() == width as usize * height as usize,
        AssetError::G8Size,
    )?;
    let mut pixels = Vec::with_capacity(data.len() * 4);
    for &value in data {
        pixels.extend_from_slice(&[value, value, value, 255]);
    }
    Ok(pixels)
}

/// PF_DXT1 and PF_DXT5 blocks to RGBA (C++ `dxt`): 4x4 blocks in rows, the partial blocks of an edge cut off. The
/// integer rounding of the colour expansion and the palette is the C++ importer's.
pub fn dxt(data: &[u8], width: u32, height: u32, dxt5: bool) -> Result<Vec<u8>, AssetError> {
    let block_bytes = if dxt5 { 16 } else { 8 };
    texture_dimensions(width, height)?;
    check(
        data.len() == width.div_ceil(4) as usize * height.div_ceil(4) as usize * block_bytes,
        AssetError::DxtSize,
    )?;
    let (w, h) = (width as usize, height as usize);
    let mut pixels = vec![0u8; w * h * 4];
    let mut r = Reader::new(data);
    for by in (0..h).step_by(4) {
        for bx in (0..w).step_by(4) {
            let mut alpha = [0u32; 8];
            let mut alpha_bits = 0u64;
            if dxt5 {
                alpha[0] = u32::from(take_byte(&mut r)?);
                alpha[1] = u32::from(take_byte(&mut r)?);
                for i in 0..6 {
                    alpha_bits |= u64::from(take_byte(&mut r)?) << (8 * i);
                }
                if alpha[0] > alpha[1] {
                    for i in 1..=6u32 {
                        alpha[i as usize + 1] = ((7 - i) * alpha[0] + i * alpha[1]) / 7;
                    }
                } else {
                    for i in 1..=4u32 {
                        alpha[i as usize + 1] = ((5 - i) * alpha[0] + i * alpha[1]) / 5;
                    }
                    alpha[6] = 0;
                    alpha[7] = 255;
                }
            }
            let color0 = read_u16(&mut r)?;
            let color1 = read_u16(&mut r)?;
            let mut colors = [[0u32; 4]; 4];
            for (i, color) in [color0, color1].into_iter().enumerate() {
                let c = u32::from(color);
                colors[i] = [
                    ((c >> 11) * 255 + 15) / 31,
                    (((c >> 5) & 63) * 255 + 31) / 63,
                    ((c & 31) * 255 + 15) / 31,
                    255,
                ];
            }
            let (c0, c1) = (colors[0], colors[1]);
            if color0 > color1 || dxt5 {
                colors[2] = std::array::from_fn(|k| (2 * c0[k] + c1[k]) / 3);
                colors[3] = std::array::from_fn(|k| (c0[k] + 2 * c1[k]) / 3);
            } else {
                colors[2] = std::array::from_fn(|k| (c0[k] + c1[k]) / 2);
                colors[3] = [0; 4];
            }
            let bits = r.u32()?;
            for i in 0..16usize {
                let mut color = colors[((bits >> (i * 2)) & 3) as usize];
                if dxt5 {
                    color[3] = alpha[((alpha_bits >> (i * 3)) & 7) as usize];
                }
                let (x, y) = (bx + i % 4, by + i / 4);
                if x < w && y < h {
                    let at = (y * w + x) * 4;
                    for k in 0..4 {
                        // Every palette entry is 0..=255 by construction.
                        pixels[at + k] = color[k] as u8;
                    }
                }
            }
        }
    }
    Ok(pixels)
}

/// Lane R8-UPRENDER (from upstream BL2_ReBased `4ddaf5ef`): whether any visible pixel `(x < width && y < height)`
/// in a raw BC1 (`PF_DXT1`) mip decodes to an alpha
/// below `255` (1-bit transparent black), matching [`dxt`] without allocating RGBA pixels.
pub fn bc1_has_alpha_below_255(
    data: &[u8],
    width: u32,
    height: u32,
) -> Result<bool, AssetError> {
    let expected = CompressedFormat::Bc1.expected_bytes(width, height)?;
    check(data.len() == expected, AssetError::DxtSize)?;
    let (w, h) = (width as usize, height as usize);
    let mut blocks = data.chunks_exact(8);
    for by in (0..h).step_by(4) {
        let full_y = by + 4 <= h;
        for bx in (0..w).step_by(4) {
            let Some(block) = blocks.next() else {
                return Err(AssetError::DxtSize);
            };
            let color0 = u16::from_le_bytes([block[0], block[1]]);
            let color1 = u16::from_le_bytes([block[2], block[3]]);
            // When color0 > color1, all four BC1 palette entries have alpha 255.
            if color0 > color1 {
                continue;
            }
            let bits = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
            if full_y && bx + 4 <= w {
                // Any 2-bit index equal to 0b11 maps to transparent black (alpha = 0).
                if ((bits & (bits >> 1)) & 0x5555_5555) != 0 {
                    return Ok(true);
                }
            } else {
                for i in 0..16usize {
                    if ((bits >> (i * 2)) & 3) == 3 {
                        let (x, y) = (bx + i % 4, by + i / 4);
                        if x < w && y < h {
                            return Ok(true);
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

/// Lane R8-UPRENDER (from upstream BL2_ReBased `4ddaf5ef`): whether any visible pixel `(x < width && y < height)`
/// in a raw BC3 (`PF_DXT5`) mip decodes to an alpha
/// below `255`, matching [`dxt`] without allocating RGBA pixels.
pub fn bc3_has_alpha_below_255(
    data: &[u8],
    width: u32,
    height: u32,
) -> Result<bool, AssetError> {
    let expected = CompressedFormat::Bc3.expected_bytes(width, height)?;
    check(data.len() == expected, AssetError::DxtSize)?;
    let (w, h) = (width as usize, height as usize);
    let mut blocks = data.chunks_exact(16);
    for by in (0..h).step_by(4) {
        let full_y = by + 4 <= h;
        for bx in (0..w).step_by(4) {
            let Some(block) = blocks.next() else {
                return Err(AssetError::DxtSize);
            };
            let a0 = u32::from(block[0]);
            let a1 = u32::from(block[1]);
            let mut alpha_bits = 0u64;
            for (i, &byte) in block[2..8].iter().enumerate() {
                alpha_bits |= u64::from(byte) << (8 * i);
            }
            if a0 > a1 {
                // All interpolated alphas (indices 1..=7) are strictly < a0 <= 255; only index 0 can be 255.
                if a0 < 255 {
                    return Ok(true);
                }
                if full_y && bx + 4 <= w {
                    if alpha_bits != 0 {
                        return Ok(true);
                    }
                } else {
                    for i in 0..16usize {
                        if ((alpha_bits >> (i * 3)) & 7) != 0 {
                            let (x, y) = (bx + i % 4, by + i / 4);
                            if x < w && y < h {
                                return Ok(true);
                            }
                        }
                    }
                }
            } else {
                if a0 == 255 && a1 == 255 && alpha_bits == 0 {
                    continue;
                }
                let mut alpha = [0u32; 8];
                alpha[0] = a0;
                alpha[1] = a1;
                for i in 1..=4u32 {
                    alpha[i as usize + 1] = ((5 - i) * a0 + i * a1) / 5;
                }
                alpha[6] = 0;
                alpha[7] = 255;
                let full = full_y && bx + 4 <= w;
                for i in 0..16usize {
                    if alpha[((alpha_bits >> (i * 3)) & 7) as usize] < 255 {
                        if full {
                            return Ok(true);
                        }
                        let (x, y) = (bx + i % 4, by + i / 4);
                        if x < w && y < h {
                            return Ok(true);
                        }
                    }
                }
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ow_package::schema::SchemaTyper;
    use ow_package::testkit::{PackageBuilder, words};

    /// A Texture2D-like export (invented values): a 4-byte prefix, a `Format` and a `TextureFileCacheName` tag,
    /// `None`, 16 bytes, then the mip records (`assets_test.py`'s `texture_mips`).
    fn texture_package(class: &str, format: &str, mips: &[(&[u8], u32, u32, u32)]) -> Package {
        texture_package_with(class, format, mips, 0)
    }

    /// [`texture_package`] with `trailer` invented bytes after the mip records.
    fn texture_package_with(
        class: &str,
        format: &str,
        mips: &[(&[u8], u32, u32, u32)],
        trailer: usize,
    ) -> Package {
        let mut b = PackageBuilder::new_empty();
        b.names(["None"]);
        let cls = b.add_import("Core", "Class", 0, class);
        let mut payload = words(&[0]);
        let detail = b.fname("EPixelFormat", 0);
        let value = b.fname(format, 0);
        payload.extend(b.tag_detail("Format", "ByteProperty", &detail, &value));
        let cache = b.fname("TestCache", 0);
        payload.extend(b.tag("TextureFileCacheName", "NameProperty", &cache));
        payload.extend(b.none());
        payload.extend(vec![0u8; 16]);
        payload.extend(words(&[mips.len() as u32]));
        for (block, flags, width, height) in mips {
            payload.extend(words(&[*flags, block.len() as u32, block.len() as u32, 0]));
            if flags & (BULK_STREAMED | BULK_UNUSED) == 0 {
                payload.extend_from_slice(block);
            }
            payload.extend(words(&[*width, *height]));
        }
        payload.extend(vec![0x5au8; trailer]);
        b.add_export(cls, "Probe", payload);
        Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap()
    }

    /// Lane V2-WATER: a TextureCube-like export (invented values): a 4-byte prefix, the face object tags given, `None`,
    /// then `trailer` bytes; six Texture2D-classed exports 2..=7 for the faces to name.
    fn cube_package(class: &str, faces: &[(&str, i32)], trailer: usize) -> Package {
        let mut b = PackageBuilder::new_empty();
        b.names(["None"]);
        let cls = b.add_import("Core", "Class", 0, class);
        let mut payload = words(&[0]);
        for (name, r) in faces {
            payload.extend(b.object_tag(name, *r));
        }
        payload.extend(b.none());
        payload.extend(vec![0x5au8; trailer]);
        b.add_export(cls, "Probe_Cube", payload);
        let tex = b.add_import("Core", "Class", 0, "Texture2D");
        for i in 0..6 {
            b.add_export(tex, &format!("Probe_Face{i}"), words(&[0]));
        }
        Package::from_decoded(Default::default(), "probe".into(), b.build()).unwrap()
    }

    #[test]
    fn texture_cube_faces_read_six_face_tags_and_refuse_a_missing_one() {
        let all: Vec<(&str, i32)> = CUBE_FACES.iter().copied().zip(2..).collect();
        let p = cube_package("TextureCube", &all, 3);
        let read = texture_cube_faces(&p, 1, 4).unwrap();
        assert_eq!(read.faces, [2, 3, 4, 5, 6, 7]);
        assert_eq!(read.trailing, 3);
        // A missing face, a null face, or another class is refused.
        let p = cube_package("TextureCube", &all[..5], 0);
        assert_eq!(texture_cube_faces(&p, 1, 4).unwrap_err(), AssetError::CubeFace);
        let mut null = all.clone();
        null[2].1 = 0;
        let p = cube_package("TextureCube", &null, 0);
        assert_eq!(texture_cube_faces(&p, 1, 4).unwrap_err(), AssetError::CubeFace);
        let p = cube_package("Texture2D", &all, 0);
        assert_eq!(texture_cube_faces(&p, 1, 4).unwrap_err().to_string(), "export is not TextureCube");
    }

    #[test]
    fn cube_faces_share_their_largest_common_square_mip() {
        let face = |sizes: &[u32], format: PixelFormat| TextureAsset {
            path: "P.Face".into(),
            format,
            cache_name: String::new(),
            serialized_mip_count: sizes.len(),
            mips: sizes
                .iter()
                .enumerate()
                .map(|(i, &s)| TextureMip {
                    index: i,
                    flags: 0,
                    decoded_bytes: 0,
                    stored_bytes: 0,
                    offset: 0,
                    width: s,
                    height: s,
                    rgba: vec![1; (s * s * 4) as usize],
                    blocks: Vec::new(),
                })
                .collect(),
            class: "Texture2D".into(),
            srgb: Some(true),
            compression: None,
            lod_group: None,
            unavailable: Vec::new(),
            blocks: None,
        };
        let mut faces: Vec<TextureAsset> = (0..6).map(|_| face(&[8, 4, 2], PixelFormat::Dxt1)).collect();
        faces[3] = face(&[4, 2], PixelFormat::Dxt1);
        assert_eq!(check_cube_faces(&faces).unwrap(), (4, [1, 1, 1, 0, 1, 1]));
        faces[5] = face(&[4, 2], PixelFormat::Dxt5);
        assert_eq!(check_cube_faces(&faces).unwrap_err(), AssetError::CubeFaceShape);
        assert_eq!(check_cube_faces(&faces[..5]).unwrap_err(), AssetError::CubeFaceShape);
    }

    #[test]
    fn lighting_textures_read_as_textures_and_end_at_their_trailer() {
        let gray: &[u8] = &[7, 9, 11, 13];
        let lighting =
            |p: &Package| read_lighting_texture(p, 1, 4, &SchemaTyper::new_empty(), Path::new("."));
        let lm = texture_package_with(
            "LightMapTexture2D",
            "PF_G8",
            &[(gray, 0, 2, 2)],
            LIGHTMAP_TRAILER,
        );
        let asset = lighting(&lm).unwrap();
        assert_eq!((asset.mips.len(), asset.mips[0].width), (1, 2));
        // The C++-parity reader still refuses the class.
        assert_eq!(
            read(&lm).unwrap_err().to_string(),
            "export is not Texture2D or TerrainWeightMapTexture"
        );
        let sm = texture_package_with(
            "ShadowMapTexture2D",
            "PF_G8",
            &[(gray, 0, 2, 2)],
            TEXTURE_TRAILER,
        );
        assert!(lighting(&sm).is_ok());
        // A trailer of another size, or another class, is refused.
        for (class, trailer) in [
            ("LightMapTexture2D", TEXTURE_TRAILER),
            ("ShadowMapTexture2D", LIGHTMAP_TRAILER),
        ] {
            let p = texture_package_with(class, "PF_G8", &[(gray, 0, 2, 2)], trailer);
            assert_eq!(
                lighting(&p).unwrap_err().to_string(),
                "lighting texture payload does not end where its class's trailer does"
            );
        }
        let plain = texture_package_with("Texture2D", "PF_G8", &[(gray, 0, 2, 2)], TEXTURE_TRAILER);
        assert_eq!(
            lighting(&plain).unwrap_err().to_string(),
            "export is not LightMapTexture2D or ShadowMapTexture2D"
        );
    }

    fn read(package: &Package) -> Result<TextureAsset, AssetError> {
        read_texture(package, 1, 4, &SchemaTyper::new_empty(), Path::new("."))
    }

    /// Lane R8-UPRENDER: invented BC blocks for the kept-block tests (`n` blocks, each different).
    fn invented_blocks(n: usize, block: usize, seed: u8) -> Vec<u8> {
        (0..n * block).map(|i| (i as u8).wrapping_mul(37).wrapping_add(seed)).collect()
    }

    #[test]
    fn kept_blocks_decode_to_what_the_ordinary_reader_gives() {
        for (format, block) in [("PF_DXT1", 8usize), ("PF_DXT5", 16)] {
            // 8x8, 4x4, 2x2 and 1x1 mips (invented bytes; the 2x2 and 1x1 mips are one partial block each).
            let m0 = invented_blocks(4, block, 1);
            let m1 = invented_blocks(1, block, 2);
            let m2 = invented_blocks(1, block, 3);
            let m3 = invented_blocks(1, block, 4);
            let p = texture_package("Texture2D", format, &[(&m0, 0, 8, 8), (&m1, 0, 4, 4), (&m2, 0, 2, 2), (&m3, 0, 1, 1)]);
            let decoded = read_texture(&p, 1, 4, &SchemaTyper::new_empty(), Path::new(".")).unwrap();
            let kept = read_texture_blocks(&p, 1, 4, &SchemaTyper::new_empty(), Path::new("."), Missing::Skip).unwrap();
            assert!(kept.blocks.is_some());
            assert_eq!(kept.mips[0].blocks, m0);
            assert!(kept.mips.iter().all(|m| m.rgba.is_empty()));
            for i in 0..4 {
                let want = decoded.mips[i].rgba.chunks_exact(4).any(|p| p[3] != 255);
                assert_eq!(kept.mip_has_alpha_below_255(i).unwrap().unwrap(), want, "{format} mip {i}");
                assert_eq!(decoded.mip_has_alpha_below_255(i).unwrap().unwrap(), want);
            }
            assert_eq!(kept.decode_blocks().unwrap(), decoded);
        }
        // A block payload of the wrong size is refused as the decoder refuses it.
        let short = invented_blocks(3, 8, 0);
        let p = texture_package("Texture2D", "PF_DXT1", &[(&short, 0, 8, 8)]);
        let e = read_texture_blocks(&p, 1, 4, &SchemaTyper::new_empty(), Path::new("."), Missing::Fail).unwrap_err();
        assert_eq!(e, read_texture(&p, 1, 4, &SchemaTyper::new_empty(), Path::new(".")).unwrap_err());
        // Uncompressed formats decode as usual.
        let g8 = [7u8; 16];
        let p = texture_package("Texture2D", "PF_G8", &[(&g8, 0, 4, 4)]);
        let kept = read_texture_blocks(&p, 1, 4, &SchemaTyper::new_empty(), Path::new("."), Missing::Fail).unwrap();
        assert_eq!(kept.blocks, None);
        assert_eq!(kept, read_texture(&p, 1, 4, &SchemaTyper::new_empty(), Path::new(".")).unwrap());
    }

    #[test]
    fn block_alpha_checks_match_the_decoder_on_partial_and_mode_blocks() {
        // BC1: color0 <= color1 with index 3 (transparent black) in the pixel outside a 3x3 mip's view, then inside.
        let mut bc1 = vec![0x00, 0x10, 0x00, 0x20, 0, 0, 0, 0];
        bc1[7] = 0b1100_0000; // pixel 15 (x 3, y 3): outside 3x3
        let rgba = dxt(&bc1, 3, 3, false).unwrap();
        assert!(!rgba.chunks_exact(4).any(|p| p[3] != 255));
        assert!(!bc1_has_alpha_below_255(&bc1, 3, 3).unwrap());
        assert!(bc1_has_alpha_below_255(&bc1, 4, 4).unwrap());
        // BC3: a0 > a1 with a0 = 255 and every index 0 is opaque; a0 <= a1 with index 7 (255) everywhere is opaque.
        let mut bc3 = vec![0u8; 16];
        bc3[0] = 255;
        bc3[1] = 10;
        assert!(!bc3_has_alpha_below_255(&bc3, 4, 4).unwrap());
        bc3[2] = 1; // pixel 0 takes index 1 (alpha 10)
        assert!(bc3_has_alpha_below_255(&bc3, 4, 4).unwrap());
        let mut bc3 = vec![0u8; 16];
        bc3[0] = 10;
        bc3[1] = 20;
        for b in &mut bc3[2..8] {
            *b = 0xff;
        }
        let want = dxt(&bc3, 4, 4, true).unwrap().chunks_exact(4).any(|p| p[3] != 255);
        assert_eq!(bc3_has_alpha_below_255(&bc3, 4, 4).unwrap(), want);
        assert!(bc3_has_alpha_below_255(&bc3[..8], 4, 4).is_err());
    }

    #[test]
    fn dxt1_red_and_transparent_blocks() {
        let red = [0x00, 0xf8, 0, 0, 0, 0, 0, 0];
        assert_eq!(dxt(&red, 4, 4, false).unwrap(), [255, 0, 0, 255].repeat(16));
        // color0 <= color1 with index 3 everywhere: transparent black.
        let clear = [0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff];
        assert_eq!(dxt(&clear, 4, 4, false).unwrap(), vec![0u8; 64]);
        // A 2x3 image cuts the block's edge off.
        assert_eq!(dxt(&red, 2, 3, false).unwrap(), [255, 0, 0, 255].repeat(6));
        assert_eq!(dxt(&red[..7], 4, 4, false), Err(AssetError::DxtSize));
    }

    #[test]
    fn dxt5_alpha_palette() {
        let mut block = vec![64, 0, 0, 0, 0, 0, 0, 0];
        block.extend_from_slice(&[0x00, 0xf8, 0, 0, 0, 0, 0, 0]);
        assert_eq!(dxt(&block, 4, 4, true).unwrap(), [255, 0, 0, 64].repeat(16));
        // Index 2 of an 8-entry ramp from 70 down to 0: (6*70 + 0) / 7 = 60.
        let mut ramp = vec![70, 0, 0b0000_0010, 0, 0, 0, 0, 0];
        ramp.extend_from_slice(&[0x00, 0xf8, 0, 0, 0, 0, 0, 0]);
        let pixels = dxt(&ramp, 4, 4, true).unwrap();
        assert_eq!(pixels[3], 60);
        assert_eq!(pixels[7], 70);
    }

    #[test]
    fn argb_and_g8_swizzle() {
        assert_eq!(argb(vec![3, 17, 241, 0], 1, 1).unwrap(), [241, 17, 3, 0]);
        assert_eq!(argb(vec![3, 17, 241], 1, 1), Err(AssetError::ArgbSize));
        assert_eq!(
            grayscale(&[0, 37], 2, 1).unwrap(),
            [0, 0, 0, 255, 37, 37, 37, 255]
        );
        assert_eq!(
            grayscale(&[0], 16385, 1),
            Err(AssetError::TextureDimensions)
        );
        assert_eq!(
            grayscale(&[0], 16384, 16384),
            Err(AssetError::TextureDimensions)
        );
    }

    #[test]
    fn textures_read_their_resident_mips() {
        let red: &[u8] = &[0x00, 0xf8, 0, 0, 0, 0, 0, 0];
        let green: &[u8] = &[0xe0, 0x07, 0, 0, 0, 0, 0, 0];
        let package = texture_package(
            "Texture2D",
            "PF_DXT1",
            &[(red, 0, 4, 4), (green, 0, 4, 4), (red, 32, 4, 4)],
        );
        let asset = read(&package).unwrap();
        assert_eq!(
            (asset.path.as_str(), asset.format, asset.cache_name.as_str()),
            ("Probe", PixelFormat::Dxt1, "TestCache")
        );
        assert_eq!((asset.serialized_mip_count, asset.mips.len()), (3, 2));
        assert_eq!(asset.mips[1].rgba, [0, 255, 0, 255].repeat(16));
        assert!(!asset.mips[0].streamed());
    }

    #[test]
    fn texture_refusals_carry_the_cxx_texts() {
        let gray: &[u8] = &[0, 37, 128, 255];
        let cases: Vec<(Package, AssetError)> = vec![
            (
                texture_package("TerrainWeightMapTexture", "PF_A8R8G8B8", &[(gray, 0, 1, 1)]),
                AssetError::TerrainFormat,
            ),
            (
                texture_package("Texture2D", "PF_Unknown", &[(gray, 0, 2, 2)]),
                AssetError::UnsupportedFormat,
            ),
            (
                texture_package("StaticMesh", "PF_G8", &[(gray, 0, 2, 2)]),
                AssetError::NotTexture,
            ),
            (
                texture_package("Texture2D", "PF_G8", &[(gray, 2, 2, 2)]),
                AssetError::BulkFlags,
            ),
            (
                texture_package("Texture2D", "PF_G8", &[(gray, 0, 0, 2)]),
                AssetError::MipDimensions,
            ),
            (
                texture_package("Texture2D", "PF_G8", &[(gray, 0, 3, 2)]),
                AssetError::G8Size,
            ),
            (
                texture_package("Texture2D", "PF_G8", &[]),
                AssetError::MipCount,
            ),
            (
                texture_package("Texture2D", "PF_G8", &[(gray, 32, 2, 2)]),
                AssetError::NoResidentMip,
            ),
        ];
        for (package, expected) in cases {
            assert_eq!(read(&package), Err(expected.clone()), "{expected}");
        }
        assert_eq!(
            AssetError::TerrainFormat.to_string(),
            "TerrainWeightMapTexture importer supports PF_G8 only"
        );
    }

    /// Lane V0-TEXFMT: a streamed top mip whose cache file is absent fails the strict read and is left out, with its
    /// reason, by the [`Missing::Skip`] read, which keeps the inline mips (invented values).
    #[test]
    fn a_missing_cache_leaves_the_streamed_mips_out_when_asked() {
        let red: &[u8] = &[0x00, 0xf8, 0, 0, 0, 0, 0, 0];
        let streamed = [0u8; 32];
        let package = texture_package(
            "Texture2D",
            "PF_DXT1",
            &[(&streamed, BULK_STREAMED, 8, 8), (red, 0, 4, 4), (red, 0, 2, 2)],
        );
        let root = std::env::temp_dir().join(format!("ow-assets-no-tfc-{}", std::process::id()));
        let with = |missing| {
            read_texture_with(&package, 1, 4, &SchemaTyper::new_empty(), &root, missing)
        };
        assert_eq!(with(Missing::Fail), Err(AssetError::TfcOpen));
        assert_eq!(read(&package), Err(AssetError::TfcOpen));
        let asset = with(Missing::Skip).unwrap();
        assert_eq!(asset.mips.iter().map(|m| m.index).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(asset.unavailable.len(), 1);
        let u = &asset.unavailable[0];
        assert_eq!(
            (u.index, u.width, u.height, u.cache_name.as_str(), &u.reason),
            (0, 8, 8, "TestCache", &AssetError::TfcOpen)
        );
        assert!(!asset.has_top_mip());

        // Nothing readable is still no resident mip; a fully inline texture has its top mip.
        let only = texture_package("Texture2D", "PF_DXT1", &[(&streamed, BULK_STREAMED, 8, 8)]);
        assert_eq!(
            read_texture_with(&only, 1, 4, &SchemaTyper::new_empty(), &root, Missing::Skip),
            Err(AssetError::NoResidentMip)
        );
        let inline = texture_package("Texture2D", "PF_DXT1", &[(red, 0, 4, 4)]);
        let asset =
            read_texture_with(&inline, 1, 4, &SchemaTyper::new_empty(), &root, Missing::Skip)
                .unwrap();
        assert!(asset.has_top_mip() && asset.unavailable.is_empty());

        // A payload that was had and does not decode still fails the texture.
        let bad = texture_package(
            "Texture2D",
            "PF_DXT1",
            &[(&streamed, BULK_STREAMED, 8, 8), (&red[..4], 0, 4, 4)],
        );
        assert_eq!(
            read_texture_with(&bad, 1, 4, &SchemaTyper::new_empty(), &root, Missing::Skip),
            Err(AssetError::DxtSize)
        );
    }

    #[test]
    fn the_format_tag_reads_without_decoding() {
        let gray: &[u8] = &[0, 37, 128, 255];
        let package = texture_package("Texture2D", "PF_Unknown", &[(gray, 0, 2, 2)]);
        assert_eq!(format_tag(&package, 1, 4).unwrap(), "PF_Unknown");
    }

    #[test]
    fn counts_stay_inside_the_reader() {
        let data = words(&[2, 0, 0]);
        assert_eq!(count(&mut Reader::new(&data), 4), Ok(2));
        assert_eq!(
            count(&mut Reader::new(&data), 5),
            Err(AssetError::ArrayPastPayload)
        );
        assert_eq!(
            count(&mut Reader::new(&data).with_limit(8), 4),
            Err(AssetError::ArrayPastPayload)
        );
        assert_eq!(
            count(&mut Reader::new(&words(&[u32::MAX])), 1),
            Err(AssetError::NegativeCount)
        );
        assert_eq!(
            count(&mut Reader::new(&data), 0),
            Err(AssetError::ZeroStride)
        );
    }
}
