//! Parsing of the on-disk BLP headers.

use crate::error::{Error, Result};

/// Number of mip levels a BLP file can reference.
pub const MAX_MIP_LEVELS: usize = 16;

/// Size of a `BLP2` header in bytes.
pub const BLP2_HEADER_SIZE: usize = 1172;

/// Size of a `BLP1` header in bytes.
pub const BLP1_HEADER_SIZE: usize = 1172;

const PALETTE_OFFSET: usize = 148;

/// S3TC flavour used by a `BLP2` texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DxtKind {
    /// BC1: 8 bytes per 4x4 block, 1-bit punch-through alpha.
    Dxt1,
    /// BC2: 16 bytes per 4x4 block, explicit 4-bit alpha.
    Dxt3,
    /// BC3: 16 bytes per 4x4 block, interpolated 8-bit alpha.
    Dxt5,
}

impl DxtKind {
    /// Size of a single 4x4 block in bytes.
    #[must_use]
    pub const fn block_size(self) -> usize {
        match self {
            Self::Dxt1 => 8,
            Self::Dxt3 | Self::Dxt5 => 16,
        }
    }
}

/// How the pixel payload of a BLP file is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Content {
    /// A complete JPEG stream stored verbatim.
    Jpeg,
    /// 256-entry palette plus one index byte per pixel.
    Palette,
    /// S3TC block compression.
    Dxt(DxtKind),
    /// Uncompressed BGRA, one 32-bit word per pixel.
    Uncompressed,
}

/// A parsed BLP header.
#[derive(Debug, Clone)]
pub struct BlpInfo {
    /// Container version: `1` for `BLP1`, `2` for `BLP2`.
    pub version: u8,
    /// How the pixel payload is stored.
    pub content: Content,
    /// Width of the base mip level in pixels.
    pub width: u32,
    /// Height of the base mip level in pixels.
    pub height: u32,
    /// Bits of alpha per pixel (`0`, `1`, `4` or `8`).
    pub alpha_depth: u8,
    /// Raw `alpha_type` field, meaningful for `BLP2` only.
    pub alpha_type: u8,
    /// Number of mip levels present in the file.
    pub mip_levels: usize,
    /// Byte offset of every mip level.
    pub offsets: [u32; MAX_MIP_LEVELS],
    /// Byte length of every mip level.
    pub lengths: [u32; MAX_MIP_LEVELS],
    /// Palette entries expanded to RGBA.
    pub palette: [[u8; 4]; 256],
}

impl BlpInfo {
    /// Parse a BLP header from the start of `bytes`.
    ///
    /// Only the first 1172 bytes are inspected, the pixel payload is not read.
    ///
    /// # Errors
    ///
    /// Returns [`Error::BadMagic`] when the buffer does not start with `BLP1`
    /// or `BLP2`, [`Error::Truncated`] for buffers shorter than a header, and
    /// [`Error::UnsupportedCompression`] / [`Error::UnsupportedAlphaType`] for
    /// variants this crate does not implement.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let magic: [u8; 4] = bytes
            .get(..4)
            .and_then(|s| s.try_into().ok())
            .ok_or(Error::Truncated { needed: 4, found: bytes.len() })?;

        match &magic {
            b"BLP1" => Self::parse_blp1(bytes),
            b"BLP2" => Self::parse_blp2(bytes),
            _ => Err(Error::BadMagic(magic)),
        }
    }

    fn parse_blp1(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < BLP1_HEADER_SIZE {
            return Err(Error::Truncated { needed: BLP1_HEADER_SIZE, found: bytes.len() });
        }

        let compression = read_u32(bytes, 4)?;
        let width = read_u32(bytes, 12)?;
        let height = read_u32(bytes, 16)?;

        let (offsets, lengths) = read_mip_tables(bytes)?;
        let palette = read_palette(bytes)?;

        let content = match compression {
            0 => Content::Jpeg,
            1 => Content::Palette,
            other => {
                return Err(Error::UnsupportedCompression(u8::try_from(other).unwrap_or(u8::MAX)));
            }
        };

        // BLP1 never declares its alpha in the header; the palette variant
        // simply appends a 1-bit alpha plane when it is present.
        let alpha_depth =
            if content == Content::Palette && has_blp1_alpha(width, height, lengths[0]) {
                1
            } else {
                0
            };

        Ok(Self {
            version: 1,
            content,
            width,
            height,
            alpha_depth,
            alpha_type: 0,
            mip_levels: count_levels(&offsets, &lengths),
            offsets,
            lengths,
            palette,
        })
    }

    fn parse_blp2(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < BLP2_HEADER_SIZE {
            return Err(Error::Truncated { needed: BLP2_HEADER_SIZE, found: bytes.len() });
        }

        let ty = read_u32(bytes, 4)?;
        let compression = read_u8(bytes, 8)?;
        let alpha_depth = read_u8(bytes, 9)?;
        let alpha_type = read_u8(bytes, 10)?;
        let width = read_u32(bytes, 12)?;
        let height = read_u32(bytes, 16)?;

        let (offsets, lengths) = read_mip_tables(bytes)?;
        let palette = read_palette(bytes)?;

        let content = if ty == 0 {
            Content::Jpeg
        } else {
            match compression {
                1 => Content::Palette,
                2 => Content::Dxt(match alpha_type {
                    0 => DxtKind::Dxt1,
                    1 => DxtKind::Dxt3,
                    7 => DxtKind::Dxt5,
                    other => return Err(Error::UnsupportedAlphaType(other)),
                }),
                3 => Content::Uncompressed,
                other => return Err(Error::UnsupportedCompression(other)),
            }
        };

        Ok(Self {
            version: 2,
            content,
            width,
            height,
            alpha_depth,
            alpha_type,
            mip_levels: count_levels(&offsets, &lengths),
            offsets,
            lengths,
            palette,
        })
    }

    /// Dimensions of mip level `level`, clamped to at least one pixel.
    #[must_use]
    pub fn level_dimensions(&self, level: usize) -> (u32, u32) {
        let shift = u32::try_from(level).unwrap_or(u32::MAX);
        ((self.width >> shift).max(1), (self.height >> shift).max(1))
    }
}

fn has_blp1_alpha(width: u32, height: u32, payload_len: u32) -> bool {
    let pixels = u64::from(width) * u64::from(height);
    let alpha = u64::from(width.div_ceil(8)) * u64::from(height);
    u64::from(payload_len) >= pixels + alpha
}

fn count_levels(offsets: &[u32; MAX_MIP_LEVELS], lengths: &[u32; MAX_MIP_LEVELS]) -> usize {
    offsets
        .iter()
        .zip(lengths)
        .take_while(|(offset, length)| **offset != 0 && **length != 0)
        .count()
}

fn read_mip_tables(bytes: &[u8]) -> Result<([u32; MAX_MIP_LEVELS], [u32; MAX_MIP_LEVELS])> {
    let mut offsets = [0u32; MAX_MIP_LEVELS];
    let mut lengths = [0u32; MAX_MIP_LEVELS];

    for (i, slot) in offsets.iter_mut().enumerate() {
        *slot = read_u32(bytes, 20 + i * 4)?;
    }
    for (i, slot) in lengths.iter_mut().enumerate() {
        *slot = read_u32(bytes, 84 + i * 4)?;
    }

    Ok((offsets, lengths))
}

fn read_palette(bytes: &[u8]) -> Result<[[u8; 4]; 256]> {
    let mut palette = [[0u8; 4]; 256];
    for (i, entry) in palette.iter_mut().enumerate() {
        let word = read_u32(bytes, PALETTE_OFFSET + i * 4)?;
        // Stored as BGRA in little-endian order.
        *entry = [(word >> 16) as u8, (word >> 8) as u8, word as u8, (word >> 24) as u8];
    }
    Ok(palette)
}

fn read_u8(bytes: &[u8], offset: usize) -> Result<u8> {
    bytes.get(offset).copied().ok_or(Error::Truncated { needed: offset + 1, found: bytes.len() })
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32> {
    let slice = bytes
        .get(offset..offset + 4)
        .ok_or(Error::Truncated { needed: offset + 4, found: bytes.len() })?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
