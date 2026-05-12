//! Round-trip tests for the encoder and decoder.

#![allow(clippy::unwrap_used)]

use blp::{EncodeOptions, EncoderCompression, MipmapMode};

fn gradient(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.push((x * 255 / width.max(1)) as u8);
            pixels.push((y * 255 / height.max(1)) as u8);
            pixels.push(128);
            pixels.push(255);
        }
    }
    pixels
}

fn mean_channel_error(left: &[u8], right: &[u8]) -> f64 {
    assert_eq!(left.len(), right.len());
    let total: u64 = left.iter().zip(right).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
    total as f64 / left.len() as f64
}

#[test]
fn uncompressed_round_trip_is_lossless() {
    let (width, height) = (13, 7);
    let pixels = gradient(width, height);

    let file = blp::encode(&pixels, width, height, &EncodeOptions::new()).unwrap();
    let decoded = blp::decode(&file).unwrap();

    assert_eq!(decoded.width, width);
    assert_eq!(decoded.height, height);
    assert_eq!(decoded.rgba, pixels);
}

#[test]
fn uncompressed_keeps_alpha() {
    let pixels = [10u8, 20, 30, 40].repeat(16);
    let file = blp::encode(&pixels, 4, 4, &EncodeOptions::new()).unwrap();

    let info = blp::BlpInfo::parse(&file).unwrap();
    assert_eq!(info.alpha_depth, 8);

    let decoded = blp::decode(&file).unwrap();
    assert_eq!(decoded.rgba, pixels);
}

#[test]
fn dxt1_round_trip_stays_close() {
    let (width, height) = (32, 32);
    let pixels = gradient(width, height);
    let options =
        EncodeOptions { compression: EncoderCompression::Dxt1, mipmaps: MipmapMode::None };

    let file = blp::encode(&pixels, width, height, &options).unwrap();
    let decoded = blp::decode(&file).unwrap();

    assert_eq!((decoded.width, decoded.height), (width, height));
    assert!(mean_channel_error(&decoded.rgba, &pixels) < 12.0, "DXT1 error too large");
}

#[test]
fn dxt5_round_trip_keeps_alpha() {
    let (width, height) = (16, 16);
    let mut pixels = Vec::new();
    for i in 0..width * height {
        pixels.extend_from_slice(&[200, 100, 50, (i % 256) as u8]);
    }
    let options =
        EncodeOptions { compression: EncoderCompression::Dxt5, mipmaps: MipmapMode::None };

    let file = blp::encode(&pixels, width, height, &options).unwrap();
    let decoded = blp::decode(&file).unwrap();

    assert_eq!((decoded.width, decoded.height), (width, height));
    assert!(mean_channel_error(&decoded.rgba, &pixels) < 8.0, "DXT5 error too large");
}

#[test]
fn mipmap_chain_covers_every_level_down_to_one_pixel() {
    let (width, height) = (64, 64);
    let pixels = gradient(width, height);
    let options = EncodeOptions {
        compression: EncoderCompression::Uncompressed,
        mipmaps: MipmapMode::Generate,
    };

    let file = blp::encode(&pixels, width, height, &options).unwrap();
    let info = blp::BlpInfo::parse(&file).unwrap();

    // 64, 32, 16, 8, 4, 2, 1
    assert_eq!(info.mip_levels, 7);

    for level in 0..info.mip_levels {
        let decoded = blp::decode_mip(&file, level).unwrap();
        assert_eq!(decoded.width, 64 >> level);
        assert_eq!(decoded.rgba.len(), (decoded.width * decoded.height * 4) as usize);
    }
}

#[test]
fn missing_mip_level_is_an_error() {
    let pixels = vec![0u8; 4 * 4 * 4];
    let file = blp::encode(&pixels, 4, 4, &EncodeOptions::new()).unwrap();
    assert!(blp::decode_mip(&file, 3).is_err());
}

#[test]
fn garbage_input_is_rejected() {
    let error = blp::decode(b"not a blp file at all").unwrap_err();
    assert!(matches!(error, blp::Error::BadMagic(_)));
}

#[test]
fn short_input_is_rejected() {
    assert!(matches!(blp::decode(b"BLP"), Err(blp::Error::Truncated { .. })));
    assert!(matches!(blp::decode(b"BLP2"), Err(blp::Error::Truncated { .. })));
}

#[test]
fn wrong_pixel_buffer_is_rejected() {
    let error = blp::encode(&[0u8; 3], 4, 4, &EncodeOptions::new()).unwrap_err();
    assert!(matches!(error, blp::Error::WrongPayloadSize { .. }));
}
