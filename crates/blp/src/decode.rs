//! Turning BLP files into RGBA8 pixels.

use crate::dxt;
use crate::error::{Error, Result};
use crate::header::{BlpInfo, Content};

/// A decoded mip level, always tightly packed and non-premultiplied RGBA8.
#[derive(Debug, Clone)]
pub struct Decoded {
    /// Header of the source file.
    pub info: BlpInfo,
    /// Zero-based index of the mip level that was decoded.
    pub level: usize,
    /// Width of this mip level in pixels.
    pub width: u32,
    /// Height of this mip level in pixels.
    pub height: u32,
    /// `width * height * 4` bytes of RGBA8 data, top-down and not premultiplied.
    pub rgba: Vec<u8>,
}

impl Decoded {
    /// Borrow the pixel data as `width * height * 4` bytes.
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.rgba
    }
}

/// Decode the base (largest) mip level.
///
/// # Errors
///
/// See [`decode_mip`].
pub fn decode(bytes: &[u8]) -> Result<Decoded> {
    decode_mip(bytes, 0)
}

/// Decode mip level `level`, where `0` is the base level.
///
/// # Errors
///
/// Returns an error when the buffer is not a BLP file, when the header uses a
/// variant this crate does not implement, when the requested mip level is
/// absent, or when the payload is truncated.
pub fn decode_mip(bytes: &[u8], level: usize) -> Result<Decoded> {
    let info = BlpInfo::parse(bytes)?;

    let offset = *info.offsets.get(level).ok_or(Error::MissingMipLevel { level })?;
    let length = *info.lengths.get(level).ok_or(Error::MissingMipLevel { level })?;
    if offset == 0 || length == 0 {
        return Err(Error::MissingMipLevel { level });
    }

    let end = (offset as usize).checked_add(length as usize).ok_or(Error::MipOutOfBounds {
        level,
        offset,
        length,
        size: bytes.len(),
    })?;
    let payload = bytes.get(offset as usize..end).ok_or(Error::MipOutOfBounds {
        level,
        offset,
        length,
        size: bytes.len(),
    })?;

    let (width, height) = info.level_dimensions(level);
    if width == 0 || height == 0 {
        return Err(Error::InvalidDimensions { width, height });
    }

    let (width, height, rgba) = match info.content {
        Content::Jpeg => decode_jpeg(payload)?,
        Content::Uncompressed => (width, height, decode_uncompressed(payload, width, height)?),
        Content::Palette => (width, height, decode_palette(payload, &info)?),
        Content::Dxt(kind) => (width, height, decode_dxt(payload, width, height, kind)?),
    };

    Ok(Decoded { info, level, width, height, rgba })
}

fn decode_jpeg(payload: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let image = image::load_from_memory_with_format(payload, image::ImageFormat::Jpeg)?;
    let image = image.to_rgba8();
    let (width, height) = image.dimensions();
    Ok((width, height, image.into_raw()))
}

fn decode_uncompressed(payload: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let expected = pixel_count(width, height)?.saturating_mul(4);
    let payload = payload
        .get(..expected)
        .ok_or(Error::WrongPayloadSize { expected, found: payload.len() })?;

    // Stored as BGRA, exposed as RGBA.
    let mut rgba = Vec::with_capacity(expected);
    for pixel in payload.chunks_exact(4) {
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
    }
    Ok(rgba)
}

fn decode_palette(payload: &[u8], info: &BlpInfo) -> Result<Vec<u8>> {
    let (width, height) = (info.width as usize, info.height as usize);
    let pixels = pixel_count(info.width, info.height)?;

    let indices = payload
        .get(..pixels)
        .ok_or(Error::WrongPayloadSize { expected: pixels, found: payload.len() })?;
    let alpha_plane = &payload[pixels..];

    // `BLP1` always uses a 1-bit alpha plane, `BLP2` declares the depth.
    let alpha_depth = info.alpha_depth;
    let row_bytes = match alpha_depth {
        0 => 0,
        1 => width.div_ceil(8),
        4 => width.div_ceil(2),
        _ => width,
    };
    let has_alpha = alpha_depth > 0 && alpha_plane.len() >= row_bytes * height;

    let mut rgba = Vec::with_capacity(pixels * 4);
    for y in 0..height {
        for x in 0..width {
            let entry = info.palette[indices[y * width + x] as usize];
            let mut alpha = entry[3];

            if alpha_depth > 0 {
                alpha = if has_alpha {
                    let row = &alpha_plane[y * row_bytes..(y + 1) * row_bytes];
                    match alpha_depth {
                        1 => u8::from(row[x / 8] >> (7 - x % 8) & 1 == 1) * 255,
                        4 => {
                            let byte = row[x / 2];
                            let nibble = if x % 2 == 0 { byte & 0x0f } else { byte >> 4 };
                            nibble * 17
                        }
                        _ => row[x],
                    }
                } else {
                    255
                };
            }

            rgba.extend_from_slice(&[entry[0], entry[1], entry[2], alpha]);
        }
    }

    Ok(rgba)
}

fn decode_dxt(
    payload: &[u8],
    width: u32,
    height: u32,
    kind: crate::header::DxtKind,
) -> Result<Vec<u8>> {
    let blocks = (width.div_ceil(4) as usize) * (height.div_ceil(4) as usize);
    let expected = blocks * kind.block_size();
    let payload = payload
        .get(..expected)
        .ok_or(Error::WrongPayloadSize { expected, found: payload.len() })?;
    Ok(dxt::decode(payload, width, height, kind))
}

fn pixel_count(width: u32, height: u32) -> Result<usize> {
    (width as usize).checked_mul(height as usize).ok_or(Error::InvalidDimensions { width, height })
}
