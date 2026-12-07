//! Koebi's image codec, built on `koebi-core` alone (ADR 0031).
//!
//! - [`encode_png`] and [`decode_png`]: PNG in 8-bit RGBA, for the previews `.koebi` files
//!   carry, the golden images of tests and the platforms' icon files. The decoder reads what
//!   other tools write in this format (every deflate block type, any row filter) and refuses
//!   damaged data with a [`PngError`], never more data than the image holds.
//! - [`shrink`]: an image fitted into a square by averaging, weighted by alpha: the thumbnails
//!   of `koebi --thumbnail` and of Explorer.
//!
//! Images of the canvas (#20) will add pixel formats here.

mod deflate;
mod png;
mod resize;

use std::fmt;

pub use png::{decode_png, encode_png};
pub use resize::shrink;

/// Why PNG data could not be decoded, or pixels encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PngError {
    /// The data does not start with the PNG signature.
    NotPng,
    /// The data ends in the middle of a structure.
    Truncated,
    /// Valid PNG using a feature this codec does not implement.
    Unsupported(&'static str),
    /// Checksums or structure are invalid.
    Corrupt(&'static str),
    /// Pixels to encode or shrink that do not fill their image exactly.
    Size {
        /// The image's width, in pixels.
        width: u32,
        /// Its height, in pixels.
        height: u32,
        /// The bytes given, four a pixel expected.
        bytes: usize,
    },
}

impl fmt::Display for PngError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotPng => f.write_str("not a PNG file"),
            Self::Truncated => f.write_str("truncated PNG file"),
            Self::Unsupported(what) => write!(f, "unsupported PNG feature: {what}"),
            Self::Corrupt(what) => write!(f, "corrupt PNG file: {what}"),
            Self::Size {
                width,
                height,
                bytes,
            } => write!(
                f,
                "{bytes} bytes cannot be the RGBA pixels of a {width} × {height} image"
            ),
        }
    }
}

impl std::error::Error for PngError {}
