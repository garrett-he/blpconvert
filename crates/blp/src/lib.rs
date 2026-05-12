//! A pure-Rust decoder and encoder for Blizzard's `BLP1` and `BLP2` textures.
//!
//! `BLP` is the texture container used by Warcraft III, World of Warcraft and
//! other titles built on the same engine. Two variants exist in the wild and
//! both are supported here:
//!
//! * **`BLP2`** — the World of Warcraft container. Stores S3TC
//!   ([`DxtKind::Dxt1`] / [`DxtKind::Dxt3`] / [`DxtKind::Dxt5`]), palettised or
//!   raw BGRA payloads.
//! * **`BLP1`** — the Warcraft III container. Stores either a 256-entry palette
//!   with a 1-bit alpha plane, or a verbatim JPEG stream.
//!
//! Decoding always produces tightly packed, non-premultiplied RGBA8 data.
//! Encoding currently writes `BLP2` only.
//!
//! # Decoding
//!
//! ```no_run
//! use std::fs;
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = fs::read("samples/Ability_Ambush.blp")?;
//! let image = blp::decode(&bytes)?;
//! assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
//! # Ok(())
//! # }
//! ```
//!
//! # Encoding
//!
//! ```
//! let pixels = vec![255u8; 8 * 8 * 4];
//! let file = blp::encode(&pixels, 8, 8, &blp::EncodeOptions::new())?;
//! let round_trip = blp::decode(&file)?;
//! assert_eq!(round_trip.width, 8);
//! # Ok::<(), blp::Error>(())
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(test, allow(clippy::unwrap_used))]

mod decode;
mod dxt;
mod encode;
mod error;
mod header;

pub use decode::{Decoded, decode, decode_mip};
pub use encode::{EncodeOptions, EncoderCompression, MipmapMode, encode};
pub use error::{Error, Result};
pub use header::{BlpInfo, Content, DxtKind, MAX_MIP_LEVELS};
