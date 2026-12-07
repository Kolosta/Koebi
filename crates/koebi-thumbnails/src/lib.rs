//! Explorer's thumbnails of `.koebi` documents ([ADR 0031](../../../docs/adr/0031-koebi-document-file.md)).
//!
//! Built as `koebi_thumbnails.dll`, this crate is a COM in-process server that Explorer loads
//! (in its isolated thumbnail process) to draw a document's thumbnail: the preview every saved
//! document carries. Koebi registers it for the user beside its document type
//! (`koebi_platform::register_document_type`), under the class id [`CLSID`].
//!
//! - [`preview`] reads the preview of a document from a stream, through the file's section
//!   table: the header, the table and the `PREV` section, nothing else.
//! - [`thumbnail`] decodes it, shrinks it to fit the size Explorer asks for, and gives
//!   premultiplied BGRA rows top down, what a 32-bit DIB section with alpha holds.
//! - On Windows, the COM server: `DllGetClassObject` and `DllCanUnloadNow`, a class factory,
//!   and the provider, which implements `IInitializeWithStream` and `IThumbnailProvider`. It is
//!   written with raw FFI (the FFI glue of rule 4 in CLAUDE.md).
//!
//! Reading and drawing are tested on every system, the COM surface on Windows, by calling the
//! server's exports as Explorer does.

use std::fmt;
use std::io::{Read, Seek};

use koebi_doc::file::FileError;
use koebi_image::PngError;

#[cfg(windows)]
mod com;

/// The class id of Koebi's thumbnail provider, as the registry writes it.
pub const CLSID: &str = "{8B54E760-531A-4E5B-87A1-D0F6D18DDB26}";

/// The file name of the server, beside `koebi.exe`.
pub const LIBRARY: &str = "koebi_thumbnails.dll";

/// The largest side of a thumbnail: what Explorer asks for its largest icons.
pub const MAX_SIDE: u32 = 2560;

/// Why a document gives no thumbnail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThumbnailError {
    /// The document cannot be read.
    File(FileError),
    /// It carries no preview: it was never saved by a Koebi that draws one.
    NoPreview,
    /// Its preview cannot be decoded.
    Image(PngError),
}

impl fmt::Display for ThumbnailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => write!(f, "{error}"),
            Self::NoPreview => f.write_str("the document carries no preview"),
            Self::Image(error) => write!(f, "the preview: {error}"),
        }
    }
}

impl std::error::Error for ThumbnailError {}

/// A thumbnail: premultiplied BGRA, rows top down, four bytes a pixel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumbnail {
    /// Its width, in pixels.
    pub width: u32,
    /// Its height, in pixels.
    pub height: u32,
    /// Its pixels.
    pub bgra: Vec<u8>,
}

/// The preview (a PNG) of the document `reader` reads, read through its section table alone.
///
/// # Errors
///
/// [`ThumbnailError::File`] when the document cannot be read, [`ThumbnailError::NoPreview`]
/// when it has no preview.
pub fn preview(reader: &mut (impl Read + Seek)) -> Result<Vec<u8>, ThumbnailError> {
    koebi_doc::file::read_preview_from(reader)
        .map_err(ThumbnailError::File)?
        .ok_or(ThumbnailError::NoPreview)
}

/// The thumbnail of the preview `png`, shrunk to fit in a square of `side` pixels (at most
/// [`MAX_SIDE`]): never larger than the preview itself.
///
/// # Errors
///
/// [`ThumbnailError::Image`] when the preview cannot be decoded.
pub fn thumbnail(png: &[u8], side: u32) -> Result<Thumbnail, ThumbnailError> {
    let (width, height, rgba) = koebi_image::decode_png(png).map_err(ThumbnailError::Image)?;
    let (width, height, rgba) = koebi_image::shrink(width, height, &rgba, side.min(MAX_SIDE))
        .map_err(ThumbnailError::Image)?;
    let mut bgra = rgba;
    for pixel in bgra.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        let premultiply =
            |value: u8| u8::try_from((u16::from(value) * alpha + 127) / 255).unwrap_or(u8::MAX);
        let (red, green, blue) = (pixel[0], pixel[1], pixel[2]);
        pixel[0] = premultiply(blue);
        pixel[1] = premultiply(green);
        pixel[2] = premultiply(red);
    }
    Ok(Thumbnail {
        width,
        height,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use koebi_doc::file::{DocumentFile, write};

    use super::*;

    /// A `width` × `height` preview: the left half opaque orange, the right half half-covered
    /// blue.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut rgba = Vec::new();
        for _ in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(if x < width / 2 {
                    &[255, 128, 0, 255]
                } else {
                    &[0, 0, 255, 128]
                });
            }
        }
        koebi_image::encode_png(width, height, &rgba).unwrap()
    }

    fn document(preview: Option<Vec<u8>>) -> Vec<u8> {
        let (document, _) = koebi_doc::ops::new_document().unwrap();
        write(&DocumentFile {
            document,
            preview,
            ..DocumentFile::default()
        })
    }

    #[test]
    fn the_preview_is_read_from_the_document() {
        let preview = png(8, 4);
        let bytes = document(Some(preview.clone()));
        assert_eq!(super::preview(&mut Cursor::new(&bytes)), Ok(preview));
        let bytes = document(None);
        assert_eq!(
            super::preview(&mut Cursor::new(&bytes)),
            Err(ThumbnailError::NoPreview)
        );
        assert_eq!(
            super::preview(&mut Cursor::new(b"not a document")),
            Err(ThumbnailError::File(FileError::NotKoebi))
        );
    }

    #[test]
    fn thumbnails_are_premultiplied_bgra_fitted_to_the_size_asked() {
        let thumbnail = thumbnail(&png(8, 4), 4).unwrap();
        assert_eq!((thumbnail.width, thumbnail.height), (4, 2));
        assert_eq!(thumbnail.bgra.len(), 4 * 2 * 4);
        // Orange: blue, green, red, opaque.
        assert_eq!(&thumbnail.bgra[..4], &[0, 128, 255, 255]);
        // Blue at half coverage, premultiplied.
        assert_eq!(&thumbnail.bgra[12..16], &[128, 0, 0, 128]);
        // A size larger than the preview keeps the preview's size.
        let full = super::thumbnail(&png(8, 4), 256).unwrap();
        assert_eq!((full.width, full.height), (8, 4));
    }

    #[test]
    fn a_damaged_preview_gives_no_thumbnail() {
        let mut damaged = png(8, 4);
        let last = damaged.len() - 20;
        damaged[last] ^= 0xFF;
        assert!(matches!(
            thumbnail(&damaged, 64),
            Err(ThumbnailError::Image(_))
        ));
        assert_eq!(
            thumbnail(b"nothing", 64),
            Err(ThumbnailError::Image(PngError::NotPng))
        );
    }

    #[test]
    fn the_class_id_is_a_registry_guid() {
        assert_eq!(CLSID.len(), 38);
        assert!(CLSID.starts_with('{') && CLSID.ends_with('}'));
        for (index, c) in CLSID[1..37].char_indices() {
            if [8, 13, 18, 23].contains(&index) {
                assert_eq!(c, '-');
            } else {
                assert!(c.is_ascii_hexdigit());
            }
        }
    }
}
