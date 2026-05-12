//! Writing `BLP2` files.

use crate::dxt;
use crate::error::{Error, Result};
use crate::header::{BLP2_HEADER_SIZE, DxtKind, MAX_MIP_LEVELS};

/// Pixel encoding used when writing a new BLP file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncoderCompression {
    /// Raw BGRA. Lossless and the only mode that never alters colours.
    #[default]
    Uncompressed,
    /// `DXT1`: 8 bytes per block, no alpha (alpha is discarded).
    Dxt1,
    /// `DXT3`: 16 bytes per block with explicit 4-bit alpha.
    Dxt3,
    /// `DXT5`: 16 bytes per block with interpolated 8-bit alpha.
    Dxt5,
}

/// Whether to write a full mip chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MipmapMode {
    /// Write the base level only.
    #[default]
    None,
    /// Write a power-of-two chain down to 1x1, capped at 16 levels.
    Generate,
}

/// Options for [`encode`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Pixel encoding to use.
    pub compression: EncoderCompression,
    /// Whether to generate a mipmap chain.
    pub mipmaps: MipmapMode,
}

impl EncodeOptions {
    /// Lossless `BLP2` with a single level.
    #[must_use]
    pub const fn new() -> Self {
        Self { compression: EncoderCompression::Uncompressed, mipmaps: MipmapMode::None }
    }
}

/// Encode tight RGBA8 pixels as a `BLP2` file.
///
/// `rgba` must contain exactly `width * height * 4` bytes. The output always
/// starts with a full 1172-byte header, so the result can be written straight to
/// disk.
///
/// # Errors
///
/// Returns [`Error::InvalidDimensions`] when a dimension is zero or the image is
/// too large to address, and [`Error::WrongPayloadSize`] when `rgba` does not
/// match the declared dimensions.
pub fn encode(rgba: &[u8], width: u32, height: u32, options: &EncodeOptions) -> Result<Vec<u8>> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidDimensions { width, height });
    }

    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or(Error::InvalidDimensions { width, height })?;
    if rgba.len() != expected {
        return Err(Error::WrongPayloadSize { expected, found: rgba.len() });
    }

    let levels = build_levels(rgba, width, height, options.mipmaps);
    let payloads: Vec<Vec<u8>> = levels
        .iter()
        .map(|(w, h, pixels)| encode_payload(pixels, *w, *h, options.compression))
        .collect();

    let has_alpha = levels[0].2.chunks_exact(4).any(|pixel| pixel[3] != 255);
    let (compression, alpha_type, alpha_depth) = match options.compression {
        EncoderCompression::Uncompressed => {
            let depth = u8::from(has_alpha) * 8;
            (3, depth, depth)
        }
        EncoderCompression::Dxt1 => (2, 0, 0),
        EncoderCompression::Dxt3 => (2, 1, 4),
        EncoderCompression::Dxt5 => (2, 7, 8),
    };

    let mut out = vec![0u8; BLP2_HEADER_SIZE];
    out[..4].copy_from_slice(b"BLP2");
    put_u32(&mut out, 4, 1); // type 1 = BLP / DXTC / uncompressed
    out[8] = compression;
    out[9] = alpha_depth;
    out[10] = alpha_type;
    out[11] = u8::from(payloads.len() > 1);
    put_u32(&mut out, 12, width);
    put_u32(&mut out, 16, height);

    let mut offset = BLP2_HEADER_SIZE as u32;
    for (index, payload) in payloads.iter().enumerate() {
        let length =
            u32::try_from(payload.len()).map_err(|_| Error::InvalidDimensions { width, height })?;
        put_u32(&mut out, 20 + index * 4, offset);
        put_u32(&mut out, 84 + index * 4, length);
        offset = offset.checked_add(length).ok_or(Error::InvalidDimensions { width, height })?;
    }

    for payload in &payloads {
        out.extend_from_slice(payload);
    }

    Ok(out)
}

fn build_levels(
    rgba: &[u8],
    width: u32,
    height: u32,
    mode: MipmapMode,
) -> Vec<(u32, u32, Vec<u8>)> {
    let mut levels = vec![(width, height, rgba.to_vec())];
    if mode == MipmapMode::None {
        return levels;
    }

    let (mut current_width, mut current_height) = (width, height);
    while (current_width > 1 || current_height > 1) && levels.len() < MAX_MIP_LEVELS {
        let next_width = (current_width / 2).max(1);
        let next_height = (current_height / 2).max(1);

        let last = &levels[levels.len() - 1].2;
        let pixels = halve(last, current_width, current_height, next_width, next_height);
        levels.push((next_width, next_height, pixels));

        current_width = next_width;
        current_height = next_height;
    }

    levels
}

fn halve(src: &[u8], width: u32, height: u32, next_width: u32, next_height: u32) -> Vec<u8> {
    let mut out = vec![0u8; (next_width as usize) * (next_height as usize) * 4];

    for y in 0..next_height {
        for x in 0..next_width {
            let mut sum = [0u32; 4];
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(width - 1);
                    let sy = (y * 2 + dy).min(height - 1);
                    let index = ((sy * width + sx) as usize) * 4;
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(src[index + channel]);
                    }
                }
            }

            let dst = ((y * next_width + x) as usize) * 4;
            for (channel, total) in sum.iter().enumerate() {
                out[dst + channel] = (*total / 4) as u8;
            }
        }
    }

    out
}

fn encode_payload(
    rgba: &[u8],
    width: u32,
    height: u32,
    compression: EncoderCompression,
) -> Vec<u8> {
    match compression {
        EncoderCompression::Uncompressed => to_bgra(rgba),
        EncoderCompression::Dxt1 => dxt::encode(rgba, width, height, DxtKind::Dxt1),
        EncoderCompression::Dxt3 => dxt::encode(rgba, width, height, DxtKind::Dxt3),
        EncoderCompression::Dxt5 => dxt::encode(rgba, width, height, DxtKind::Dxt5),
    }
}

fn to_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for pixel in rgba.chunks_exact(4) {
        out.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    out
}

fn put_u32(buf: &mut [u8], offset: usize, value: u32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
