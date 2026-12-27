//! Reading a recent document's preview, on a reading thread: the PNG its file carries, through
//! its section table alone, decoded and shrunk to the side it shows at.

use std::fs::File;
use std::io::{BufReader, ErrorKind};
use std::path::Path;

use koebi_image::PngError;

/// A preview read: premultiplied 8-bit RGBA, gamma-encoded, rows top down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Thumbnail {
    /// Its width, in texels.
    pub(crate) width: u32,
    /// Its height, in texels.
    pub(crate) height: u32,
    /// Its texels, four bytes each.
    pub(crate) rgba: Vec<u8>,
}

impl Thumbnail {
    /// Whether it has texels, all of them, and fits in a cell of `side`.
    pub(super) fn fits(&self, side: u32) -> bool {
        let (width, height) = (self.width, self.height);
        (1..=side).contains(&width)
            && (1..=side).contains(&height)
            && u64::try_from(self.rgba.len()) == Ok(u64::from(width) * u64::from(height) * 4)
    }
}

/// The preview of the document `path`, shrunk to fit in a square of `side` texels, read
/// through its section table alone. A document saved without one, or gone since the list was
/// read, has none; another failure is logged.
pub(crate) fn read_preview(path: &Path, side: u32) -> Option<Thumbnail> {
    let file = match File::open(path) {
        Ok(file) => file,
        // The splash screen's next look tells.
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            koebi_core::warn!("cannot read the preview of {}: {error}", path.display());
            return None;
        }
    };
    let png = match koebi_doc::file::read_preview_from(&mut BufReader::new(file)) {
        Ok(png) => png?,
        Err(error) => {
            koebi_core::warn!("cannot read the preview of {}: {error}", path.display());
            return None;
        }
    };
    thumbnail(&png, side)
        .inspect_err(|error| {
            koebi_core::warn!("cannot read the preview of {}: {error}", path.display());
        })
        .ok()
}

/// The preview `png` decoded, shrunk to fit in a square of `side` texels (never enlarged), its
/// colors premultiplied by their alpha.
pub(super) fn thumbnail(png: &[u8], side: u32) -> Result<Thumbnail, PngError> {
    let (width, height, rgba) = koebi_image::decode_png(png)?;
    let (width, height, mut rgba) = koebi_image::shrink(width, height, &rgba, side)?;
    for texel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u16::from(texel[3]);
        for value in &mut texel[..3] {
            *value = u8::try_from((u16::from(*value) * alpha + 127) / 255).unwrap_or(u8::MAX);
        }
    }
    Ok(Thumbnail {
        width,
        height,
        rgba,
    })
}

/// A reader that opens no file, for the tests: a document named `none` has no preview, `large`
/// one too large for its cell; a name starting with `W` gives one twice as wide as tall, any
/// other a square; its color comes from the name's first letter.
#[cfg(test)]
pub(in crate::splash) fn painted(path: &Path, side: u32) -> Option<Thumbnail> {
    let name = path.file_stem()?.to_str()?;
    let (width, height) = match name {
        "none" => return None,
        "large" => (side + 1, side + 1),
        _ if name.starts_with('W') => (side, side / 2),
        _ => (side, side),
    };
    let texel = [name.as_bytes()[0], 0x40, 0x80, 0xff];
    Some(Thumbnail {
        width,
        height,
        rgba: texel.repeat((width * height) as usize),
    })
}
