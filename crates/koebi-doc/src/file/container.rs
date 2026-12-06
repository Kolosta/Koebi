//! The container of a `.koebi` file (ADR 0031): a signature, a version and a table of sections,
//! each with its own checksum, read through the table so that a reader seeks to the one it
//! wants.
//!
//! ```text
//! offset  size  content
//!      0     8  signature "KOEBI\0\r\n"
//!      8     2  container version (1)
//!     10     2  flags (0)
//!     12     4  section count n
//!     16  32·n  section table: tag [u8; 4], flags u32, offset u64, length u64, CRC-32 u32,
//!               reserved u32
//!      …        the sections' payloads, each 8-byte aligned
//! ```

use koebi_core::checksum::crc32;

use super::bytes::{Reader, Writer};
use super::{FileError, Issue};

/// The first bytes of every `.koebi` file. The carriage return and line feed catch a transfer
/// in text mode, which changes them.
pub(super) const SIGNATURE: [u8; 8] = *b"KOEBI\0\r\n";

/// The version of the container this code writes, and the newest it reads.
pub(super) const VERSION: u16 = 1;

/// A section flag: a reader that does not know the section must refuse the file.
pub(super) const REQUIRED: u32 = 1;

/// The most sections a file holds: far more than any version writes.
const MAX_SECTIONS: usize = 1024;

/// The bytes of a table entry.
const ENTRY: usize = 32;

/// A section of a file: its tag, its flags and its bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RawSection<'a> {
    pub(super) tag: [u8; 4],
    pub(super) flags: u32,
    pub(super) data: &'a [u8],
}

/// The bytes of a file holding `sections`, in this order.
pub(super) fn write(sections: &[RawSection<'_>]) -> Vec<u8> {
    let header = 16 + ENTRY * sections.len();
    let mut offsets = Vec::with_capacity(sections.len());
    let mut at = header.next_multiple_of(8);
    for section in sections {
        offsets.push(at);
        at = (at + section.data.len()).next_multiple_of(8);
    }
    let mut writer = Writer::default();
    writer.raw(&SIGNATURE);
    writer.u16(VERSION);
    writer.u16(0);
    writer.len(sections.len());
    for (section, offset) in sections.iter().zip(&offsets) {
        writer.raw(&section.tag);
        writer.u32(section.flags);
        writer.u64(*offset as u64);
        writer.u64(section.data.len() as u64);
        writer.u32(crc32(section.data));
        writer.u32(0);
    }
    for (section, offset) in sections.iter().zip(&offsets) {
        writer.bytes.resize(*offset, 0);
        writer.raw(section.data);
    }
    writer.bytes.resize(at, 0);
    writer.bytes
}

/// The table of `bytes`: each section's tag, flags, place and checksum, unchecked.
fn table(bytes: &[u8]) -> Result<Vec<(RawSection<'_>, u32)>, FileError> {
    let mut reader = Reader::new(bytes);
    if reader.take(8).ok() != Some(&SIGNATURE[..]) {
        return Err(if bytes.starts_with(b"KOEBI") {
            FileError::Damaged("the signature, changed by a transfer in text mode".to_owned())
        } else {
            FileError::NotKoebi
        });
    }
    let version = reader.u16()?;
    if version > VERSION {
        return Err(FileError::NewerContainer(version));
    }
    let _flags = reader.u16()?;
    let count = usize::try_from(reader.u32()?).map_err(|_| FileError::Truncated)?;
    if count > MAX_SECTIONS || count * ENTRY > reader.rest() {
        return Err(FileError::Truncated);
    }
    let mut sections = Vec::with_capacity(count);
    for _ in 0..count {
        let mut tag = [0; 4];
        tag.copy_from_slice(reader.take(4)?);
        let flags = reader.u32()?;
        let offset = usize::try_from(reader.u64()?).map_err(|_| FileError::Truncated)?;
        let length = usize::try_from(reader.u64()?).map_err(|_| FileError::Truncated)?;
        let checksum = reader.u32()?;
        let _reserved = reader.u32()?;
        let data = offset
            .checked_add(length)
            .and_then(|end| bytes.get(offset..end))
            .ok_or(FileError::Truncated)?;
        if sections
            .iter()
            .any(|(other, _): &(RawSection<'_>, u32)| other.tag == tag)
        {
            return Err(FileError::Damaged(format!(
                "the section {} twice",
                tag_name(tag)
            )));
        }
        sections.push((RawSection { tag, flags, data }, checksum));
    }
    Ok(sections)
}

/// The sections of `bytes` whose checksums hold. A damaged section is an error when it is
/// required, and left out with an issue otherwise.
pub(super) fn read<'a>(
    bytes: &'a [u8],
    issues: &mut Vec<Issue>,
) -> Result<Vec<RawSection<'a>>, FileError> {
    let mut sections = Vec::new();
    for (section, checksum) in table(bytes)? {
        if crc32(section.data) == checksum {
            sections.push(section);
        } else if section.flags & REQUIRED != 0 {
            return Err(FileError::Damaged(format!(
                "the section {}",
                tag_name(section.tag)
            )));
        } else {
            issues.push(Issue::DamagedSection(tag_name(section.tag)));
        }
    }
    Ok(sections)
}

/// The section `tag` of `bytes`, read without the others: what a thumbnailer needs.
pub(super) fn find(bytes: &[u8], tag: [u8; 4]) -> Result<Option<&[u8]>, FileError> {
    for (section, checksum) in table(bytes)? {
        if section.tag == tag {
            if crc32(section.data) != checksum {
                return Err(FileError::Damaged(format!("the section {}", tag_name(tag))));
            }
            return Ok(Some(section.data));
        }
    }
    Ok(None)
}

/// A tag as text, for messages.
pub(super) fn tag_name(tag: [u8; 4]) -> String {
    tag.iter()
        .map(|&byte| {
            if byte.is_ascii_graphic() {
                char::from(byte)
            } else {
                '?'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        write(&[
            RawSection {
                tag: *b"GRPH",
                flags: REQUIRED,
                data: b"graph bytes",
            },
            RawSection {
                tag: *b"NOTE",
                flags: 0,
                data: b"x",
            },
        ])
    }

    #[test]
    fn sections_come_back_aligned_and_checked() {
        let bytes = sample();
        assert!(bytes.starts_with(&SIGNATURE));
        assert_eq!(bytes.len() % 8, 0);
        let mut issues = Vec::new();
        let sections = read(&bytes, &mut issues).unwrap();
        assert_eq!(issues, []);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].data, b"graph bytes");
        assert_eq!(sections[0].flags, REQUIRED);
        assert_eq!(sections[1].data, b"x");
        let offset = sections[1].data.as_ptr() as usize - bytes.as_ptr() as usize;
        assert_eq!(offset % 8, 0);
        assert_eq!(find(&bytes, *b"NOTE").unwrap(), Some(&b"x"[..]));
        assert_eq!(find(&bytes, *b"PREV").unwrap(), None);
    }

    #[test]
    fn damage_is_refused_or_left_out() {
        let bytes = sample();
        let mut issues = Vec::new();
        // The optional section damaged: left out, reported.
        let mut optional = bytes.clone();
        let last = optional.len() - 8;
        optional[last] ^= 1;
        let sections = read(&optional, &mut issues).unwrap();
        assert_eq!(sections.len(), 1);
        assert_eq!(issues, [Issue::DamagedSection("NOTE".to_owned())]);
        // The required one damaged: refused.
        let mut required = bytes.clone();
        let at = 16 + 2 * ENTRY + 2;
        required[at] ^= 1;
        assert!(matches!(
            read(&required, &mut issues),
            Err(FileError::Damaged(_))
        ));
        // Another file, a text-mode transfer, a newer container, a cut anywhere.
        assert_eq!(read(b"PK\x03\x04", &mut issues), Err(FileError::NotKoebi));
        let mut text_mode = bytes.clone();
        text_mode.remove(6);
        assert!(matches!(
            read(&text_mode, &mut issues),
            Err(FileError::Damaged(_))
        ));
        let mut newer = bytes.clone();
        newer[8] = 9;
        assert_eq!(read(&newer, &mut issues), Err(FileError::NewerContainer(9)));
        for cut in 0..bytes.len() - 7 {
            assert!(read(&bytes[..cut], &mut issues).is_err(), "{cut}");
        }
    }
}
