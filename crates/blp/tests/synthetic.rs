//! Tests that assemble BLP containers byte by byte.
//!
//! These reach the paths the encoder never writes: `BLP1` files and palettised
//! payloads. Everything is built in memory, so the suite ships no binary
//! fixtures.

#![allow(clippy::unwrap_used)]

const HEADER_SIZE: usize = 1172;

fn put_u32(buffer: &mut Vec<u8>, value: u32) {
    buffer.extend_from_slice(&value.to_le_bytes());
}

/// Append the two 16-entry mip tables followed by a 256-entry palette in which
/// entry `n` is opaque red with intensity `n`.
fn put_mip_tables_and_palette(buffer: &mut Vec<u8>, offset: u32, length: u32) {
    for level in 0..16 {
        put_u32(buffer, if level == 0 { offset } else { 0 });
    }
    for level in 0..16 {
        put_u32(buffer, if level == 0 { length } else { 0 });
    }
    for index in 0..256u32 {
        // BGRA little-endian: blue 0, green 0, red = index, alpha 255.
        put_u32(buffer, (index << 16) | 0xff00_0000);
    }
}

/// A 4x4 `BLP1` palette file with an optional 1-bit alpha plane.
fn blp1_palette(indices: &[u8], alpha: &[u8]) -> Vec<u8> {
    let payload_len = (indices.len() + alpha.len()) as u32;
    let mut out = Vec::with_capacity(HEADER_SIZE + payload_len as usize);

    out.extend_from_slice(b"BLP1");
    put_u32(&mut out, 1); // compression: palette
    put_u32(&mut out, 0x8); // flags: alpha present
    put_u32(&mut out, 4); // width
    put_u32(&mut out, 4); // height
    put_mip_tables_and_palette(&mut out, HEADER_SIZE as u32, payload_len);

    assert_eq!(out.len(), HEADER_SIZE);
    out.extend_from_slice(indices);
    out.extend_from_slice(alpha);
    out
}

/// A 4x4 `BLP2` palette file.
fn blp2_palette(indices: &[u8], alpha: &[u8], alpha_depth: u8) -> Vec<u8> {
    let payload_len = (indices.len() + alpha.len()) as u32;
    let mut out = Vec::with_capacity(HEADER_SIZE + payload_len as usize);

    out.extend_from_slice(b"BLP2");
    put_u32(&mut out, 1); // type: BLP
    out.push(1); // compression: palette
    out.push(alpha_depth);
    out.push(0); // alpha_type
    out.push(0); // has_mips
    put_u32(&mut out, 4); // width
    put_u32(&mut out, 4); // height
    put_mip_tables_and_palette(&mut out, HEADER_SIZE as u32, payload_len);

    assert_eq!(out.len(), HEADER_SIZE);
    out.extend_from_slice(indices);
    out.extend_from_slice(alpha);
    out
}

#[test]
fn blp1_palette_is_decoded_with_its_alpha_plane() {
    let indices: Vec<u8> = (0..16).collect();
    let alpha = [0b1111_0000, 0b1010_0000, 0b1111_1111, 0b0000_0000];
    let file = blp1_palette(&indices, &alpha);

    let info = blp::BlpInfo::parse(&file).unwrap();
    assert_eq!(info.version, 1);
    assert_eq!(info.content, blp::Content::Palette);
    assert_eq!(info.alpha_depth, 1);
    assert_eq!(info.mip_levels, 1);

    let decoded = blp::decode(&file).unwrap();
    assert_eq!((decoded.width, decoded.height), (4, 4));

    for y in 0..4usize {
        for x in 0..4usize {
            let pixel = (y * 4 + x) * 4;
            let index = (y * 4 + x) as u8;
            assert_eq!(decoded.rgba[pixel], index, "red channel at {x},{y}");
            assert_eq!(decoded.rgba[pixel + 1], 0, "green channel at {x},{y}");
            assert_eq!(decoded.rgba[pixel + 2], 0, "blue channel at {x},{y}");
        }
    }

    // Row 0 is fully opaque, row 1 alternates, row 2 is fully opaque, row 3 is
    // fully transparent.
    for x in 0..4usize {
        assert_eq!(decoded.rgba[x * 4 + 3], 255, "row 0 alpha at {x}");
        let expected = if x % 2 == 0 { 255 } else { 0 };
        assert_eq!(decoded.rgba[(4 + x) * 4 + 3], expected, "row 1 alpha at {x}");
        assert_eq!(decoded.rgba[(8 + x) * 4 + 3], 255, "row 2 alpha at {x}");
        assert_eq!(decoded.rgba[(12 + x) * 4 + 3], 0, "row 3 alpha at {x}");
    }
}

#[test]
fn blp1_palette_without_alpha_plane_is_opaque() {
    let indices: Vec<u8> = (0..16).collect();
    let file = blp1_palette(&indices, &[]);

    let info = blp::BlpInfo::parse(&file).unwrap();
    assert_eq!(info.alpha_depth, 0);

    let decoded = blp::decode(&file).unwrap();
    for pixel in decoded.rgba.chunks_exact(4) {
        assert_eq!(pixel[3], 255);
    }
}

#[test]
fn blp2_palette_with_four_bit_alpha() {
    let indices: Vec<u8> = (0..16).collect();
    // Two pixels per byte, low nibble first: 0xF 0x0 then 0x8 0x4.
    let alpha: Vec<u8> = [0x0f, 0x48].iter().copied().cycle().take(8).collect();
    let file = blp2_palette(&indices, &alpha, 4);

    let info = blp::BlpInfo::parse(&file).unwrap();
    assert_eq!(info.version, 2);
    assert_eq!(info.content, blp::Content::Palette);
    assert_eq!(info.alpha_depth, 4);

    let decoded = blp::decode(&file).unwrap();
    assert_eq!((decoded.width, decoded.height), (4, 4));

    let expected_alpha = [255u8, 0, 136, 68];
    for y in 0..4usize {
        for (x, expected) in expected_alpha.iter().enumerate() {
            let pixel = (y * 4 + x) * 4;
            assert_eq!(decoded.rgba[pixel], (y * 4 + x) as u8, "red channel at {x},{y}");
            assert_eq!(decoded.rgba[pixel + 3], *expected, "alpha at {x},{y}");
        }
    }
}

#[test]
fn truncated_palette_payload_is_rejected() {
    // Ten index bytes cannot describe sixteen pixels.
    let file = blp2_palette(&[0u8; 10], &[], 4);
    assert!(matches!(blp::decode(&file), Err(blp::Error::WrongPayloadSize { .. })));
}

#[test]
fn unknown_compression_is_rejected() {
    let mut file = blp2_palette(&[0u8; 16], &[0u8; 8], 4);
    file[8] = 9;
    assert!(matches!(blp::decode(&file), Err(blp::Error::UnsupportedCompression(9))));
}
