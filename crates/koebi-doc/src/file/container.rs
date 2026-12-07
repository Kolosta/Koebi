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

use std::io::{ErrorKind, Read, Seek, SeekFrom};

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

/// The bytes before the table: signature, version, flags and section count.
const HEADER: usize = 16;

/// The most bytes [`find_in`] reads for a section: far more than a preview holds (512 × 512
/// pixels), and a bound on what a damaged table makes it allocate.
const MAX_FOUND: u64 = 64 << 20;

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

/// An entry of the table, unchecked.
#[derive(Clone, Copy, Debug)]
struct Entry {
    tag: [u8; 4],
    flags: u32,
    offset: u64,
    length: u64,
    checksum: u32,
}

/// The section count of the header `bytes` starts with, after its signature and version are
/// checked.
fn header(bytes: &[u8]) -> Result<usize, FileError> {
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
    if count > MAX_SECTIONS {
        return Err(FileError::Truncated);
    }
    Ok(count)
}

/// The `count` entries the table `bytes` starts with.
fn entries(bytes: &[u8], count: usize) -> Result<Vec<Entry>, FileError> {
    if count * ENTRY > bytes.len() {
        return Err(FileError::Truncated);
    }
    let mut reader = Reader::new(bytes);
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let mut tag = [0; 4];
        tag.copy_from_slice(reader.take(4)?);
        let flags = reader.u32()?;
        let offset = reader.u64()?;
        let length = reader.u64()?;
        let checksum = reader.u32()?;
        let _reserved = reader.u32()?;
        entries.push(Entry {
            tag,
            flags,
            offset,
            length,
            checksum,
        });
    }
    Ok(entries)
}

/// The error of a tag found twice in the table.
fn twice(tag: [u8; 4]) -> FileError {
    FileError::Damaged(format!("the section {} twice", tag_name(tag)))
}

/// The table of `bytes`: each section's tag, flags, place and checksum, unchecked.
fn table(bytes: &[u8]) -> Result<Vec<(RawSection<'_>, u32)>, FileError> {
    let count = header(bytes)?;
    let table = bytes.get(HEADER..).ok_or(FileError::Truncated)?;
    let mut sections = Vec::with_capacity(count);
    for entry in entries(table, count)? {
        let offset = usize::try_from(entry.offset).map_err(|_| FileError::Truncated)?;
        let length = usize::try_from(entry.length).map_err(|_| FileError::Truncated)?;
        let data = offset
            .checked_add(length)
            .and_then(|end| bytes.get(offset..end))
            .ok_or(FileError::Truncated)?;
        if sections
            .iter()
            .any(|(other, _): &(RawSection<'_>, u32)| other.tag == entry.tag)
        {
            return Err(twice(entry.tag));
        }
        let section = RawSection {
            tag: entry.tag,
            flags: entry.flags,
            data,
        };
        sections.push((section, entry.checksum));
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

/// The section `tag` of the file `reader` reads, found through the table: only the header, the
/// table and that section are read. `None` when the file has no such section.
pub(super) fn find_in<R: Read + Seek>(
    reader: &mut R,
    tag: [u8; 4],
) -> Result<Option<Vec<u8>>, FileError> {
    reader
        .seek(SeekFrom::Start(0))
        .map_err(|error| io_error(&error))?;
    let mut head = [0_u8; HEADER];
    let read = fill(reader, &mut head)?;
    let count = header(&head[..read])?;
    let mut table = vec![0_u8; count * ENTRY];
    if fill(reader, &mut table)? < table.len() {
        return Err(FileError::Truncated);
    }
    let entries = entries(&table, count)?;
    for (index, entry) in entries.iter().enumerate() {
        if entries[..index].iter().any(|other| other.tag == entry.tag) {
            return Err(twice(entry.tag));
        }
    }
    let Some(entry) = entries.into_iter().find(|entry| entry.tag == tag) else {
        return Ok(None);
    };
    if entry.length > MAX_FOUND {
        return Err(FileError::Damaged(format!(
            "the section {}, too large",
            tag_name(tag)
        )));
    }
    let length = usize::try_from(entry.length).map_err(|_| FileError::Truncated)?;
    reader
        .seek(SeekFrom::Start(entry.offset))
        .map_err(|error| io_error(&error))?;
    let mut data = vec![0_u8; length];
    if fill(reader, &mut data)? < length {
        return Err(FileError::Truncated);
    }
    if crc32(&data) != entry.checksum {
        return Err(FileError::Damaged(format!("the section {}", tag_name(tag))));
    }
    Ok(Some(data))
}

/// Reads into `buffer` until it is full or the file ends; returns the bytes read.
fn fill(reader: &mut impl Read, buffer: &mut [u8]) -> Result<usize, FileError> {
    let mut read = 0;
    while read < buffer.len() {
        match reader.read(&mut buffer[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(io_error(&error)),
        }
    }
    Ok(read)
}

/// A read that failed.
fn io_error(error: &std::io::Error) -> FileError {
    if error.kind() == ErrorKind::UnexpectedEof {
        FileError::Truncated
    } else {
        FileError::Unreadable(error.to_string())
    }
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

    /// Reads that fail after `left` bytes, as a broken disk or network share would.
    struct Failing<'a> {
        bytes: std::io::Cursor<&'a [u8]>,
        left: usize,
    }

    impl Read for Failing<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if self.left == 0 {
                return Err(std::io::Error::other("the share went away"));
            }
            let len = buffer.len().min(self.left);
            let read = self.bytes.read(&mut buffer[..len])?;
            self.left -= read;
            Ok(read)
        }
    }

    impl Seek for Failing<'_> {
        fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
            self.bytes.seek(to)
        }
    }

    #[test]
    fn a_section_is_read_from_a_stream_alone() {
        let bytes = sample();
        let mut stream = std::io::Cursor::new(&bytes[..]);
        assert_eq!(
            find_in(&mut stream, *b"NOTE").unwrap().as_deref(),
            Some(&b"x"[..])
        );
        assert_eq!(
            find_in(&mut stream, *b"GRPH").unwrap().as_deref(),
            Some(&b"graph bytes"[..])
        );
        assert_eq!(find_in(&mut stream, *b"PREV").unwrap(), None);
        // The header, the table and the section, nothing else.
        let mut failing = Failing {
            bytes: std::io::Cursor::new(&bytes[..]),
            left: HEADER + 2 * ENTRY + 1,
        };
        assert_eq!(
            find_in(&mut failing, *b"NOTE").unwrap().as_deref(),
            Some(&b"x"[..])
        );
        let mut failing = Failing {
            bytes: std::io::Cursor::new(&bytes[..]),
            left: HEADER,
        };
        assert!(matches!(
            find_in(&mut failing, *b"NOTE"),
            Err(FileError::Unreadable(_))
        ));
    }

    #[test]
    fn a_stream_cut_or_damaged_is_refused() {
        let bytes = sample();
        let find = |bytes: &[u8]| find_in(&mut std::io::Cursor::new(bytes), *b"NOTE");
        // Cut anywhere before the end of the section: refused, never a panic.
        let end = bytes.len() - 7;
        for cut in 0..end {
            assert!(find(&bytes[..cut]).is_err(), "{cut}");
        }
        let mut damaged = bytes.clone();
        damaged[end - 1] ^= 1;
        assert!(matches!(find(&damaged), Err(FileError::Damaged(_))));
        assert_eq!(find(b"PK"), Err(FileError::NotKoebi));
        // Every byte of the header and the table changed: refused or read, never a panic, and
        // never more than the bound allocated.
        for at in 0..HEADER + 2 * ENTRY {
            for bit in 0..8 {
                let mut changed = bytes.clone();
                changed[at] ^= 1 << bit;
                if let Ok(Some(data)) = find(&changed) {
                    assert_eq!(data, b"x", "{at}:{bit}");
                }
            }
        }
        // The same tag twice.
        let mut twice = bytes.clone();
        twice[HEADER + ENTRY..HEADER + ENTRY + 4].copy_from_slice(b"GRPH");
        assert!(matches!(find(&twice), Err(FileError::Damaged(_))));
    }
}
