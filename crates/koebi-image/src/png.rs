//! PNG (ISO/IEC 15948) in 8-bit RGBA, not interlaced.
//!
//! - **Encoding:** each row with the filter that leaves the smallest differences, the rows
//!   compressed with LZ77 and deflate's fixed codes ([`crate::deflate`]).
//! - **Decoding:** what any tool writes in this format: the five row filters, every deflate
//!   block type, image data split across chunks, ancillary chunks skipped. Checksums, sizes and
//!   the amount of data are checked before anything is trusted.

use koebi_core::checksum::Crc32;

use crate::{PngError, deflate};

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// Bytes per pixel.
const BPP: usize = 4;

/// The largest image read or written, in pixels: 16 384 × 16 384.
const MAX_PIXELS: u64 = 1 << 28;

/// The bytes of rows of `width` RGBA pixels, each with its filter byte, for `height` rows; an
/// error beyond [`MAX_PIXELS`].
fn filtered_size(width: u32, height: u32) -> Result<(usize, usize), PngError> {
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(PngError::Unsupported("image size"));
    }
    let stride = usize::try_from(width).map_err(|_| PngError::Unsupported("image size"))? * BPP;
    let rows = usize::try_from(height).map_err(|_| PngError::Unsupported("image size"))?;
    Ok((stride, (stride + 1) * rows))
}

/// Encodes `rgba`, `width` × `height` pixels of 8-bit RGBA (straight alpha) row by row, as a
/// PNG.
///
/// # Errors
///
/// [`PngError::Size`] when `rgba` does not hold exactly `width × height` pixels, and
/// [`PngError::Unsupported`] for an empty image or one larger than 16 384 × 16 384.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, PngError> {
    let (stride, filtered) = filtered_size(width, height)?;
    if rgba.len() != filtered - filtered / (stride + 1) {
        return Err(PngError::Size {
            width,
            height,
            bytes: rgba.len(),
        });
    }

    // Each row with the filter that leaves the smallest differences: they compress best.
    let mut raw = Vec::with_capacity(filtered);
    let mut candidate = vec![0_u8; stride];
    let mut chosen = vec![0_u8; stride];
    let mut previous: Option<&[u8]> = None;
    for row in rgba.chunks_exact(stride) {
        let mut best = (u64::MAX, 0_u8);
        for filter in 0..=4 {
            filter_row(filter, row, previous, &mut candidate);
            let cost: u64 = candidate
                .iter()
                .map(|&byte| u64::from(byte.min(byte.wrapping_neg())))
                .sum();
            if cost < best.0 {
                best = (cost, filter);
                chosen.copy_from_slice(&candidate);
            }
        }
        raw.push(best.1);
        raw.extend_from_slice(&chosen);
        previous = Some(row);
    }

    let mut zlib = vec![0x78, 0x01];
    zlib.extend_from_slice(&deflate::compress(&raw));
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit, RGBA, deflate, adaptive, no interlace

    let mut png = SIGNATURE.to_vec();
    write_chunk(&mut png, *b"IHDR", &header);
    write_chunk(&mut png, *b"IDAT", &zlib);
    write_chunk(&mut png, *b"IEND", &[]);
    Ok(png)
}

/// Decodes a PNG of 8-bit RGBA pixels. Returns `(width, height, rgba)`, the pixels row by row.
///
/// # Errors
///
/// A [`PngError`] for data that is not a PNG, ends early, fails a checksum, holds more or less
/// data than its size says, or uses another pixel format, interlacing or a critical chunk this
/// codec does not know.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), PngError> {
    let mut rest = bytes.strip_prefix(&SIGNATURE).ok_or(PngError::NotPng)?;
    let mut size = None;
    let mut idat = Vec::new();
    loop {
        let (len, after) = split_u32(rest)?;
        let len = usize::try_from(len).map_err(|_| PngError::Truncated)?;
        if after.len() < len.saturating_add(8) {
            return Err(PngError::Truncated);
        }
        let (kind, after) = after.split_at(4);
        let (data, after) = after.split_at(len);
        let (crc, after) = split_u32(after)?;
        rest = after;
        if Crc32::new().update(kind).update(data).finish() != crc {
            return Err(PngError::Corrupt("chunk CRC mismatch"));
        }
        match kind {
            b"IHDR" if size.is_none() => size = Some(parse_header(data)?),
            b"IHDR" => return Err(PngError::Corrupt("two IHDR chunks")),
            b"IDAT" if size.is_some() => idat.extend_from_slice(data),
            b"IDAT" => return Err(PngError::Corrupt("image data before IHDR")),
            b"IEND" => break,
            // Critical chunks have an upper-case first letter and must be understood.
            other if other[0].is_ascii_uppercase() => {
                return Err(PngError::Unsupported("critical chunk"));
            }
            _ => {}
        }
    }
    let (width, height) = size.ok_or(PngError::Corrupt("missing IHDR"))?;
    let (stride, filtered) = filtered_size(width, height)?;
    let raw = inflate(&idat, filtered)?;
    let rgba = unfilter(&raw, stride)?;
    Ok((width, height, rgba))
}

fn parse_header(data: &[u8]) -> Result<(u32, u32), PngError> {
    if data.len() != 13 {
        return Err(PngError::Corrupt("IHDR length"));
    }
    let (width, rest) = split_u32(data)?;
    let (height, rest) = split_u32(rest)?;
    match rest {
        [8, 6, 0, 0, 0] => Ok((width, height)),
        [_, _, 0, 0, 1] => Err(PngError::Unsupported("interlacing")),
        [_, _, 0, 0, 0] => Err(PngError::Unsupported("pixel format other than 8-bit RGBA")),
        _ => Err(PngError::Corrupt("IHDR methods")),
    }
}

/// The zlib stream `zlib` decompressed: exactly `expected` bytes, its checksum checked.
fn inflate(zlib: &[u8], expected: usize) -> Result<Vec<u8>, PngError> {
    if zlib.len() < 2 {
        return Err(PngError::Truncated);
    }
    let (cmf, flg) = (zlib[0], zlib[1]);
    if cmf & 0x0F != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
        return Err(PngError::Corrupt("zlib header"));
    }
    if flg & 0x20 != 0 {
        return Err(PngError::Unsupported("zlib preset dictionary"));
    }
    let (out, end) = deflate::inflate(&zlib[2..], expected)?;
    let (checksum, _) = split_u32(&zlib[2 + end..])?;
    if checksum != adler32(&out) {
        return Err(PngError::Corrupt("adler32 mismatch"));
    }
    if out.len() != expected {
        return Err(PngError::Corrupt("image data size"));
    }
    Ok(out)
}

/// `row` filtered by `filter` (0 to 4) against the row above it, into `out`.
fn filter_row(filter: u8, row: &[u8], previous: Option<&[u8]>, out: &mut [u8]) {
    for x in 0..row.len() {
        let a = if x >= BPP { row[x - BPP] } else { 0 };
        let b = previous.map_or(0, |p| p[x]);
        let c = if x >= BPP {
            previous.map_or(0, |p| p[x - BPP])
        } else {
            0
        };
        let predictor = match filter {
            1 => a,
            2 => b,
            3 => u8::try_from(u16::midpoint(u16::from(a), u16::from(b))).unwrap_or(0),
            4 => paeth(a, b, c),
            _ => 0,
        };
        out[x] = row[x].wrapping_sub(predictor);
    }
}

/// The pixels of `raw`, rows of `stride` bytes each after a filter byte, the filters undone.
fn unfilter(raw: &[u8], stride: usize) -> Result<Vec<u8>, PngError> {
    let height = raw.len() / (stride + 1);
    let mut out = vec![0_u8; stride * height];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        let (done, current) = out.split_at_mut(y * stride);
        let previous = (y > 0).then(|| &done[(y - 1) * stride..]);
        let current = &mut current[..stride];
        for x in 0..stride {
            let a = if x >= BPP { current[x - BPP] } else { 0 };
            let b = previous.map_or(0, |p| p[x]);
            let c = if x >= BPP {
                previous.map_or(0, |p| p[x - BPP])
            } else {
                0
            };
            let predictor = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => u8::try_from(u16::midpoint(u16::from(a), u16::from(b))).unwrap_or(0),
                4 => paeth(a, b, c),
                _ => return Err(PngError::Corrupt("unknown row filter")),
            };
            current[x] = line[x].wrapping_add(predictor);
        }
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn split_u32(bytes: &[u8]) -> Result<(u32, &[u8]), PngError> {
    match bytes {
        [a, b, c, d, rest @ ..] => Ok((u32::from_be_bytes([*a, *b, *c, *d]), rest)),
        _ => Err(PngError::Truncated),
    }
}

fn write_chunk(out: &mut Vec<u8>, kind: [u8; 4], data: &[u8]) {
    let len = u32::try_from(data.len()).unwrap_or(u32::MAX);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(data);
    let crc = Crc32::new().update(&kind).update(data).finish();
    out.extend_from_slice(&crc.to_be_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1_u32, 0_u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adler32_matches_its_reference_value() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }

    #[test]
    fn encode_decode_round_trip() {
        let (width, height) = (5_u32, 3_u32);
        let rgba: Vec<u8> = (0..width * height * 4)
            .map(|i| u8::try_from(i * 7 % 256).unwrap())
            .collect();
        let png = encode_png(width, height, &rgba).unwrap();
        assert_eq!(decode_png(&png).unwrap(), (width, height, rgba));
    }

    #[test]
    fn images_compress_and_come_back() {
        let (width, height) = (200_u32, 100_u32);
        let uniform = vec![0xAB; (width * height * 4) as usize];
        let png = encode_png(width, height, &uniform).unwrap();
        assert!(png.len() < 4_000, "{} bytes", png.len());
        assert_eq!(decode_png(&png).unwrap(), (width, height, uniform));
        // A gradient: every row filter has something to do.
        #[allow(
            clippy::cast_possible_truncation,
            reason = "the low bits of the coordinates: a pattern"
        )]
        let gradient: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                [x as u8, y as u8, (x ^ y) as u8, 255]
            })
            .collect();
        let decoded = decode_png(&encode_png(width, height, &gradient).unwrap()).unwrap();
        assert_eq!(decoded, (width, height, gradient));
    }

    #[test]
    fn pixels_that_do_not_fill_the_image_are_refused() {
        assert_eq!(
            encode_png(2, 2, &[0; 15]),
            Err(PngError::Size {
                width: 2,
                height: 2,
                bytes: 15
            })
        );
        assert!(encode_png(0, 4, &[]).is_err());
        assert!(encode_png(1 << 15, 1 << 15, &[]).is_err());
    }

    #[test]
    fn stored_blocks_still_decode() {
        // 1×1 pixel, filter 0, in one stored block, as golden images were once written.
        let raw = [0, 1, 2, 3, 4];
        let mut zlib = vec![0x78, 0x01, 1, 5, 0, 0xFA, 0xFF];
        zlib.extend_from_slice(&raw);
        zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
        let mut png = SIGNATURE.to_vec();
        write_chunk(&mut png, *b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        write_chunk(&mut png, *b"IDAT", &zlib);
        write_chunk(&mut png, *b"IEND", &[]);
        assert_eq!(decode_png(&png).unwrap(), (1, 1, vec![1, 2, 3, 4]));
    }

    #[test]
    fn files_written_by_zlib_decode() {
        // 16×8 pixels written by Python's zlib: dynamic codes, every row filter, the image data
        // in two chunks and a text chunk.
        let (width, height, rgba) = decode_png(include_bytes!("../tests/files/zlib.png")).unwrap();
        assert_eq!((width, height), (16, 8));
        assert_eq!(rgba, include_bytes!("../tests/files/zlib.rgba"));
    }

    #[test]
    fn damaged_or_foreign_data_is_refused() {
        assert_eq!(decode_png(b"GIF89a"), Err(PngError::NotPng));
        let png = include_bytes!("../tests/files/zlib.png");
        for cut in 0..png.len() {
            assert!(decode_png(&png[..cut]).is_err(), "{cut}");
        }
        // Every byte changed: refused, or only some pixels differ (a flip in a CRC-checked
        // chunk is always caught).
        for at in 0..png.len() {
            let mut broken = png.to_vec();
            broken[at] ^= 0x5A;
            assert!(decode_png(&broken).is_err(), "byte {at}");
        }
    }

    #[test]
    fn a_stream_larger_than_its_image_is_refused() {
        // A 1×1 image whose data inflates to 100 000 bytes.
        let raw = vec![0_u8; 100_000];
        let mut zlib = vec![0x78, 0x01];
        zlib.extend_from_slice(&deflate::compress(&raw));
        zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
        let mut png = SIGNATURE.to_vec();
        write_chunk(&mut png, *b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        write_chunk(&mut png, *b"IDAT", &zlib);
        write_chunk(&mut png, *b"IEND", &[]);
        assert!(matches!(decode_png(&png), Err(PngError::Corrupt(_))));
    }

    #[test]
    fn row_filters_are_reversed() {
        // One 2×2 image filtered with Sub on row 0 and Up on row 1.
        let raw = [1, 10, 20, 30, 40, 5, 5, 5, 5, 2, 1, 1, 1, 1, 2, 2, 2, 2];
        let out = unfilter(&raw, 8).unwrap();
        assert_eq!(&out[..8], &[10, 20, 30, 40, 15, 25, 35, 45]);
        assert_eq!(&out[8..], &[11, 21, 31, 41, 17, 27, 37, 47]);
    }
}
