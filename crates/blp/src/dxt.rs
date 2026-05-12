//! S3TC (`DXT1`/`DXT3`/`DXT5`, a.k.a. BC1/BC2/BC3) block decoding and encoding.
//!
//! Decoding follows the S3TC specification exactly. Encoding uses a per-block
//! bounding box, which is fast and good enough for texture work; it is not a
//! quality-optimal encoder.

use crate::header::DxtKind;

/// Decode a complete mip level of S3TC blocks into tightly packed RGBA8.
///
/// `bytes` must hold exactly `ceil(width / 4) * ceil(height / 4)` blocks.
///
/// # Panics
///
/// Panics if `bytes` is shorter than the block layout requires. Callers inside
/// this crate validate the length first.
pub(crate) fn decode(bytes: &[u8], width: u32, height: u32, kind: DxtKind) -> Vec<u8> {
    let blocks_wide = width.div_ceil(4);
    let blocks_high = height.div_ceil(4);
    let block_size = kind.block_size();
    let mut out = vec![0u8; width as usize * height as usize * 4];
    let mut block = [[0u8; 4]; 16];

    for by in 0..blocks_high {
        for bx in 0..blocks_wide {
            let offset = ((by * blocks_wide + bx) as usize) * block_size;
            let src = &bytes[offset..offset + block_size];

            match kind {
                DxtKind::Dxt1 => decode_color_block(src, false, &mut block),
                DxtKind::Dxt3 => {
                    decode_color_block(&src[8..], true, &mut block);
                    decode_alpha_dxt3(&src[..8], &mut block);
                }
                DxtKind::Dxt5 => {
                    decode_color_block(&src[8..], true, &mut block);
                    decode_alpha_dxt5(&src[..8], &mut block);
                }
            }

            blit(&mut out, &block, width, height, bx, by);
        }
    }

    out
}

/// Encode a mip level of RGBA8 pixels into S3TC blocks.
pub(crate) fn encode(rgba: &[u8], width: u32, height: u32, kind: DxtKind) -> Vec<u8> {
    let blocks_wide = width.div_ceil(4);
    let blocks_high = height.div_ceil(4);
    let block_size = kind.block_size();
    let mut out = vec![0u8; (blocks_wide * blocks_high) as usize * block_size];

    for by in 0..blocks_high {
        for bx in 0..blocks_wide {
            let mut block = gather(rgba, width, height, bx, by);
            if kind == DxtKind::Dxt1 {
                // DXT1 has no interpolated alpha, everything is opaque.
                for pixel in &mut block {
                    pixel[3] = 255;
                }
            }

            let offset = ((by * blocks_wide + bx) as usize) * block_size;
            let dst = &mut out[offset..offset + block_size];

            match kind {
                DxtKind::Dxt1 => encode_color_block(&block, dst),
                DxtKind::Dxt3 => {
                    encode_alpha_dxt3(&block, &mut dst[..8]);
                    encode_color_block(&block, &mut dst[8..]);
                }
                DxtKind::Dxt5 => {
                    encode_alpha_dxt5(&block, &mut dst[..8]);
                    encode_color_block(&block, &mut dst[8..]);
                }
            }
        }
    }

    out
}

fn blit(out: &mut [u8], block: &[[u8; 4]; 16], width: u32, height: u32, bx: u32, by: u32) {
    for py in 0..4 {
        for px in 0..4 {
            let x = bx * 4 + px;
            let y = by * 4 + py;
            if x >= width || y >= height {
                continue;
            }
            let dst = ((y * width + x) as usize) * 4;
            out[dst..dst + 4].copy_from_slice(&block[(py * 4 + px) as usize]);
        }
    }
}

fn gather(rgba: &[u8], width: u32, height: u32, bx: u32, by: u32) -> [[u8; 4]; 16] {
    let mut block = [[0u8; 4]; 16];
    for py in 0..4u32 {
        for px in 0..4u32 {
            // Clamp instead of padding so partially covered blocks stay in bounds.
            let x = (bx * 4 + px).min(width - 1);
            let y = (by * 4 + py).min(height - 1);
            let src = ((y * width + x) as usize) * 4;
            block[(py * 4 + px) as usize] =
                [rgba[src], rgba[src + 1], rgba[src + 2], rgba[src + 3]];
        }
    }
    block
}

fn decode_color_block(src: &[u8], force_four_color: bool, out: &mut [[u8; 4]; 16]) {
    let c0 = u16::from_le_bytes([src[0], src[1]]);
    let c1 = u16::from_le_bytes([src[2], src[3]]);
    let bits = u32::from_le_bytes([src[4], src[5], src[6], src[7]]);
    let palette = build_palette(c0, c1, force_four_color);

    for (i, pixel) in out.iter_mut().enumerate() {
        let index = ((bits >> (i * 2)) & 0b11) as usize;
        *pixel = palette[index];
    }
}

fn encode_color_block(block: &[[u8; 4]; 16], dst: &mut [u8]) {
    let mut low = [255u8; 3];
    let mut high = [0u8; 3];
    let mut has_opaque = false;

    for pixel in block {
        if pixel[3] == 0 {
            continue;
        }
        has_opaque = true;
        for (channel, value) in pixel.iter().take(3).enumerate() {
            low[channel] = low[channel].min(*value);
            high[channel] = high[channel].max(*value);
        }
    }

    let (c0, c1) = if has_opaque {
        let mut a = pack565(low);
        let mut b = pack565(high);
        if a < b {
            std::mem::swap(&mut a, &mut b);
        }
        if a == b {
            // `c0 > c1` selects the four-colour mode; nudge to stay there.
            if a == 0 { (0u16, 0u16) } else { (a, a - 1) }
        } else {
            (a, b)
        }
    } else {
        (0u16, 0u16)
    };

    let palette = build_palette(c0, c1, false);
    let mut bits = 0u32;
    for (i, pixel) in block.iter().enumerate() {
        bits |= u32::from(nearest_index(&palette, pixel)) << (i * 2);
    }

    dst[..2].copy_from_slice(&c0.to_le_bytes());
    dst[2..4].copy_from_slice(&c1.to_le_bytes());
    dst[4..8].copy_from_slice(&bits.to_le_bytes());
}

fn build_palette(c0: u16, c1: u16, force_four_color: bool) -> [[u8; 4]; 4] {
    let a = expand565(c0);
    let b = expand565(c1);

    let mut palette = [[0u8; 4]; 4];
    palette[0] = [a[0], a[1], a[2], 255];
    palette[1] = [b[0], b[1], b[2], 255];

    if force_four_color || c0 > c1 {
        palette[2] =
            [lerp(a[0], 2, b[0], 1, 3), lerp(a[1], 2, b[1], 1, 3), lerp(a[2], 2, b[2], 1, 3), 255];
        palette[3] =
            [lerp(a[0], 1, b[0], 2, 3), lerp(a[1], 1, b[1], 2, 3), lerp(a[2], 1, b[2], 2, 3), 255];
    } else {
        palette[2] =
            [lerp(a[0], 1, b[0], 1, 2), lerp(a[1], 1, b[1], 1, 2), lerp(a[2], 1, b[2], 1, 2), 255];
        palette[3] = [0, 0, 0, 0];
    }

    palette
}

fn decode_alpha_dxt3(src: &[u8], out: &mut [[u8; 4]; 16]) {
    for (i, pixel) in out.iter_mut().enumerate() {
        let byte = src[i / 2];
        let nibble = if i % 2 == 0 { byte & 0x0f } else { byte >> 4 };
        pixel[3] = nibble * 17;
    }
}

fn encode_alpha_dxt3(block: &[[u8; 4]; 16], dst: &mut [u8]) {
    for (i, byte) in dst.iter_mut().enumerate() {
        let low = block[i * 2][3] >> 4;
        let high = block[i * 2 + 1][3] >> 4;
        *byte = low | (high << 4);
    }
}

fn decode_alpha_dxt5(src: &[u8], out: &mut [[u8; 4]; 16]) {
    let table = alpha_table(src[0], src[1]);
    let mut bits = 0u64;
    for (i, byte) in src[2..8].iter().enumerate() {
        bits |= u64::from(*byte) << (i * 8);
    }
    for (i, pixel) in out.iter_mut().enumerate() {
        pixel[3] = table[((bits >> (i * 3)) & 0b111) as usize];
    }
}

fn encode_alpha_dxt5(block: &[[u8; 4]; 16], dst: &mut [u8]) {
    let mut low = 255u8;
    let mut high = 0u8;
    for pixel in block {
        low = low.min(pixel[3]);
        high = high.max(pixel[3]);
    }

    // `a0 = max`, `a1 = min` selects the eight-value interpolation mode.
    let table = alpha_table(high, low);
    let degenerate = high == low;

    let mut bits = 0u64;
    for (i, pixel) in block.iter().enumerate() {
        let mut best = 0u8;
        let mut best_distance = u16::MAX;
        for (index, value) in table.iter().enumerate() {
            if degenerate && index > 0 {
                // Six-value mode maps the spare indices to 0 and 255.
                continue;
            }
            let distance = (i16::from(*value) - i16::from(pixel[3])).unsigned_abs();
            if distance < best_distance {
                best_distance = distance;
                best = index as u8;
            }
        }
        bits |= u64::from(best) << (i * 3);
    }

    dst[0] = high;
    dst[1] = low;
    for (i, byte) in dst[2..8].iter_mut().enumerate() {
        *byte = (bits >> (i * 8)) as u8;
    }
}

fn alpha_table(a0: u8, a1: u8) -> [u8; 8] {
    let mut table = [0u8; 8];
    table[0] = a0;
    table[1] = a1;

    let (w0, w1) = (u16::from(a0), u16::from(a1));

    if a0 > a1 {
        for (i, slot) in table[2..].iter_mut().enumerate() {
            let left = 6 - i as u16;
            let right = 1 + i as u16;
            *slot = ((w0 * left + w1 * right) / 7) as u8;
        }
    } else {
        for (i, slot) in table[2..6].iter_mut().enumerate() {
            let left = 4 - i as u16;
            let right = 1 + i as u16;
            *slot = ((w0 * left + w1 * right) / 5) as u8;
        }
        table[6] = 0;
        table[7] = 255;
    }

    table
}

fn nearest_index(palette: &[[u8; 4]; 4], pixel: &[u8; 4]) -> u8 {
    if pixel[3] == 0 && palette[3][3] == 0 {
        return 3;
    }

    let mut best = 0u8;
    let mut best_distance = u32::MAX;

    for (index, candidate) in palette.iter().enumerate() {
        if candidate[3] == 0 {
            continue;
        }
        let distance = rgb_distance(candidate, pixel);
        if distance < best_distance {
            best_distance = distance;
            best = index as u8;
        }
    }

    best
}

fn rgb_distance(a: &[u8; 4], b: &[u8; 4]) -> u32 {
    a.iter()
        .take(3)
        .zip(b.iter().take(3))
        .map(|(x, y)| {
            let delta = i32::from(*x) - i32::from(*y);
            (delta * delta) as u32
        })
        .sum()
}

fn expand565(color: u16) -> [u8; 3] {
    let r = ((color >> 11) & 0x1f) as u8;
    let g = ((color >> 5) & 0x3f) as u8;
    let b = (color & 0x1f) as u8;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

fn pack565(color: [u8; 3]) -> u16 {
    (u16::from(color[0] >> 3) << 11) | (u16::from(color[1] >> 2) << 5) | u16::from(color[2] >> 3)
}

const fn lerp(a: u8, weight_a: u16, b: u8, weight_b: u16, divisor: u16) -> u8 {
    ((a as u16 * weight_a + b as u16 * weight_b) / divisor) as u8
}
