//! Error types shared by the decoder and the encoder.

/// Convenient alias for results produced by this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong while reading, decoding or writing a BLP file.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The buffer ended before a field could be read.
    #[error("file is too short: need at least {needed} bytes, found {found}")]
    Truncated {
        /// Number of bytes required by the offending field.
        needed: usize,
        /// Number of bytes actually available.
        found: usize,
    },

    /// The four leading bytes are not `BLP1` or `BLP2`.
    #[error("not a BLP file: magic is {0:02x?}")]
    BadMagic([u8; 4]),

    /// The `compression` field holds a value this crate does not implement.
    #[error("unsupported BLP compression type {0}")]
    UnsupportedCompression(u8),

    /// The `alpha_type` field holds a value this crate does not implement.
    #[error("unsupported BLP alpha type {0}")]
    UnsupportedAlphaType(u8),

    /// The requested mip level does not exist in the file.
    #[error("the file has no mip level {level}")]
    MissingMipLevel {
        /// Zero-based index of the requested mip level.
        level: usize,
    },

    /// A mip level points outside of the file.
    #[error(
        "mip level {level} points outside the file (offset {offset} + length {length} > {size})"
    )]
    MipOutOfBounds {
        /// Zero-based index of the offending mip level.
        level: usize,
        /// Byte offset declared by the header.
        offset: u32,
        /// Byte length declared by the header.
        length: u32,
        /// Total size of the file in bytes.
        size: usize,
    },

    /// Width or height is zero, or the dimensions overflow a `usize`.
    #[error("invalid dimensions {width}x{height}")]
    InvalidDimensions {
        /// Declared width in pixels.
        width: u32,
        /// Declared height in pixels.
        height: u32,
    },

    /// The payload does not hold as many bytes as the header claims.
    #[error("expected {expected} bytes of pixel data, found {found}")]
    WrongPayloadSize {
        /// Number of bytes the header implies.
        expected: usize,
        /// Number of bytes actually available.
        found: usize,
    },

    /// An embedded JPEG stream could not be decoded.
    #[error("failed to decode the embedded JPEG stream: {0}")]
    Image(#[from] image::ImageError),
}
