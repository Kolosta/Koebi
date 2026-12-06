//! Raw deflate (RFC 1951).
//!
//! - **Compression:** LZ77 matches coded with the fixed Huffman codes, in one block.
//! - **Decompression:** every block type (stored, fixed codes, dynamic codes) as other tools
//!   write them, the output bounded by what the caller expects, so that a hostile stream cannot
//!   grow without end.

use crate::PngError;

/// The window matches are looked for in, in bytes.
const WINDOW: usize = 32_768;
/// The longest match deflate encodes.
const MAX_MATCH: usize = 258;
/// The shortest match worth encoding.
const MIN_MATCH: usize = 3;
/// How many earlier positions of the same three bytes are tried, at most.
const MAX_CHAIN: usize = 64;
/// The longest Huffman code.
const MAX_BITS: usize = 15;

/// Base length of each length code (257 to 285) and its extra bits.
const LENGTHS: [(u16, u8); 29] = [
    (3, 0),
    (4, 0),
    (5, 0),
    (6, 0),
    (7, 0),
    (8, 0),
    (9, 0),
    (10, 0),
    (11, 1),
    (13, 1),
    (15, 1),
    (17, 1),
    (19, 2),
    (23, 2),
    (27, 2),
    (31, 2),
    (35, 3),
    (43, 3),
    (51, 3),
    (59, 3),
    (67, 4),
    (83, 4),
    (99, 4),
    (115, 4),
    (131, 5),
    (163, 5),
    (195, 5),
    (227, 5),
    (258, 0),
];

/// Base distance of each distance code (0 to 29) and its extra bits.
const DISTANCES: [(u16, u8); 30] = [
    (1, 0),
    (2, 0),
    (3, 0),
    (4, 0),
    (5, 1),
    (7, 1),
    (9, 2),
    (13, 2),
    (17, 3),
    (25, 3),
    (33, 4),
    (49, 4),
    (65, 5),
    (97, 5),
    (129, 6),
    (193, 6),
    (257, 7),
    (385, 7),
    (513, 8),
    (769, 8),
    (1025, 9),
    (1537, 9),
    (2049, 10),
    (3073, 10),
    (4097, 11),
    (6145, 11),
    (8193, 12),
    (12289, 12),
    (16385, 13),
    (24577, 13),
];

/// The order the code lengths of the code length code come in, in a dynamic block's header.
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Bits written least significant first, as deflate packs them.
struct BitWriter {
    out: Vec<u8>,
    bits: u32,
    count: u32,
}

impl BitWriter {
    fn put(&mut self, value: u32, count: u32) {
        self.bits |= value << self.count;
        self.count += count;
        while self.count >= 8 {
            self.out.push(self.bits.to_le_bytes()[0]);
            self.bits >>= 8;
            self.count -= 8;
        }
    }

    /// A Huffman code, written most significant bit first.
    fn code(&mut self, code: u32, length: u32) {
        self.put(code.reverse_bits() >> (32 - length), length);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.bits.to_le_bytes()[0]);
        }
        self.out
    }
}

/// The fixed code of a literal or length symbol (0 to 287): `(code, length)`.
fn literal_code(symbol: u16) -> (u32, u32) {
    let symbol = u32::from(symbol);
    match symbol {
        0..=143 => (0x30 + symbol, 8),
        144..=255 => (0x190 + symbol - 144, 9),
        256..=279 => (symbol - 256, 7),
        _ => (0xC0 + symbol - 280, 8),
    }
}

/// The code and extra bits of a match length or distance in `table`: `(index, extra, bits)`.
fn bucket(value: u16, table: &[(u16, u8)]) -> (u16, u16, u8) {
    let index = table
        .iter()
        .rposition(|&(base, _)| base <= value)
        .unwrap_or(0);
    let (base, bits) = table[index];
    (u16::try_from(index).unwrap_or(u16::MAX), value - base, bits)
}

/// `data` compressed in one fixed-code block.
pub(crate) fn compress(data: &[u8]) -> Vec<u8> {
    let mut writer = BitWriter {
        out: Vec::with_capacity(data.len() / 4 + 16),
        bits: 0,
        count: 0,
    };
    // BFINAL = 1, BTYPE = 01 (fixed codes).
    writer.put(1, 1);
    writer.put(1, 2);
    // The last position of each three-byte prefix, and for each position the one before it.
    let mut head = vec![usize::MAX; 1 << 15];
    let mut previous = vec![usize::MAX; data.len()];
    let hash = |at: usize| {
        let key =
            (u32::from(data[at]) << 16) | (u32::from(data[at + 1]) << 8) | u32::from(data[at + 2]);
        (key.wrapping_mul(0x9E37_79B1) >> 17) as usize
    };
    let mut at = 0;
    while at < data.len() {
        let mut best = (0, 0);
        if at + MIN_MATCH <= data.len() {
            let slot = hash(at);
            let mut candidate = head[slot];
            let mut tries = 0;
            while candidate != usize::MAX && at - candidate <= WINDOW && tries < MAX_CHAIN {
                let limit = MAX_MATCH.min(data.len() - at);
                let length = (0..limit)
                    .take_while(|&offset| data[candidate + offset] == data[at + offset])
                    .count();
                if length > best.0 {
                    best = (length, at - candidate);
                    if length == limit {
                        break;
                    }
                }
                candidate = previous[candidate];
                tries += 1;
            }
            previous[at] = head[slot];
            head[slot] = at;
        }
        let (length, distance) = best;
        if length >= MIN_MATCH {
            let length16 = u16::try_from(length).unwrap_or(258);
            let (code, extra, bits) = bucket(length16, &LENGTHS);
            let (literal, size) = literal_code(257 + code);
            writer.code(literal, size);
            writer.put(u32::from(extra), u32::from(bits));
            let (code, extra, bits) = bucket(u16::try_from(distance).unwrap_or(1), &DISTANCES);
            writer.code(u32::from(code), 5);
            writer.put(u32::from(extra), u32::from(bits));
            // The positions inside the match join the chains too.
            let last = (at + length).min((data.len() + 1).saturating_sub(MIN_MATCH));
            for (inside, link) in previous.iter_mut().enumerate().take(last).skip(at + 1) {
                let slot = hash(inside);
                *link = head[slot];
                head[slot] = inside;
            }
            at += length;
        } else {
            let (literal, size) = literal_code(u16::from(data[at]));
            writer.code(literal, size);
            at += 1;
        }
    }
    let (end, size) = literal_code(256);
    writer.code(end, size);
    writer.finish()
}

/// Bits read least significant first.
struct BitReader<'a> {
    data: &'a [u8],
    at: usize,
    bit: u32,
}

impl BitReader<'_> {
    fn bit(&mut self) -> Result<u32, PngError> {
        let byte = *self.data.get(self.at).ok_or(PngError::Truncated)?;
        let value = u32::from(byte >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.at += 1;
        }
        Ok(value)
    }

    fn bits(&mut self, count: u8) -> Result<usize, PngError> {
        let mut value = 0;
        for index in 0..count {
            value |= (self.bit()? as usize) << index;
        }
        Ok(value)
    }

    /// The next symbol of `code`. Canonical codes follow each other: those of each length
    /// after the shorter ones', in symbol order.
    fn symbol(&mut self, code: &Huffman) -> Result<u16, PngError> {
        let (mut value, mut first, mut index) = (0_usize, 0_usize, 0_usize);
        for &count in &code.counts[1..] {
            value |= self.bit()? as usize;
            let count = usize::from(count);
            if value < first + count {
                return code
                    .symbols
                    .get(index + value - first)
                    .copied()
                    .ok_or(PngError::Corrupt("deflate code"));
            }
            index += count;
            first = (first + count) << 1;
            value <<= 1;
        }
        Err(PngError::Corrupt("deflate code"))
    }
}

/// A canonical Huffman code: how many codes of each length, and the symbols in code order.
struct Huffman {
    counts: [u16; MAX_BITS + 1],
    symbols: [u16; 288],
}

impl Huffman {
    /// The code of `lengths`, one per symbol (0 for a symbol without a code). A code using more
    /// combinations than its lengths hold is refused; one using fewer is kept, as a single
    /// distance code is.
    fn new(lengths: &[u8]) -> Result<Self, PngError> {
        let mut code = Self {
            counts: [0; MAX_BITS + 1],
            symbols: [0; 288],
        };
        for &length in lengths {
            let slot = code
                .counts
                .get_mut(usize::from(length))
                .ok_or(PngError::Corrupt("deflate code length"))?;
            *slot += 1;
        }
        code.counts[0] = 0;
        let mut left = 1_i32;
        for &count in &code.counts[1..] {
            left = (left << 1) - i32::from(count);
            if left < 0 {
                return Err(PngError::Corrupt("over-subscribed deflate code"));
            }
        }
        let mut next = [0_u16; MAX_BITS + 1];
        for length in 1..MAX_BITS {
            next[length + 1] = next[length] + code.counts[length];
        }
        for (symbol, &length) in lengths.iter().enumerate() {
            if length != 0 {
                let slot = &mut next[usize::from(length)];
                let at = code
                    .symbols
                    .get_mut(usize::from(*slot))
                    .ok_or(PngError::Corrupt("deflate code"))?;
                *at = u16::try_from(symbol).unwrap_or(0);
                *slot += 1;
            }
        }
        Ok(code)
    }

    /// The fixed literal and length code, and the fixed distance code.
    fn fixed() -> (Self, Self) {
        let mut lengths = [0_u8; 288];
        for (symbol, length) in lengths.iter_mut().enumerate() {
            *length = match symbol {
                0..=143 | 280..=287 => 8,
                144..=255 => 9,
                _ => 7,
            };
        }
        (
            Self::new(&lengths).expect("the fixed literal code is complete"),
            Self::new(&[5; 30]).expect("the fixed distance code is complete"),
        )
    }
}

/// The literal and distance codes of a dynamic block, read from its header.
fn dynamic_codes(reader: &mut BitReader<'_>) -> Result<(Huffman, Huffman), PngError> {
    let literals = reader.bits(5)? + 257;
    let distances = reader.bits(5)? + 1;
    let code_lengths = reader.bits(4)? + 4;
    if literals > 286 || distances > 30 {
        return Err(PngError::Corrupt("deflate code counts"));
    }
    let mut lengths = [0_u8; 19];
    for &symbol in &CODE_LENGTH_ORDER[..code_lengths] {
        lengths[symbol] = u8::try_from(reader.bits(3)?).unwrap_or(0);
    }
    let lengths_code = Huffman::new(&lengths)?;
    // The literals' lengths, then the distances', one run of lengths across both.
    let total = literals + distances;
    let mut both = [0_u8; 286 + 30];
    let mut at = 0;
    while at < total {
        let symbol = reader.symbol(&lengths_code)?;
        let (value, repeat) = match symbol {
            0..=15 => (u8::try_from(symbol).unwrap_or(0), 1),
            16 => {
                let previous = *at
                    .checked_sub(1)
                    .and_then(|before| both.get(before))
                    .ok_or(PngError::Corrupt("deflate length repeat"))?;
                (previous, 3 + reader.bits(2)?)
            }
            17 => (0, 3 + reader.bits(3)?),
            _ => (0, 11 + reader.bits(7)?),
        };
        if at + repeat > total {
            return Err(PngError::Corrupt("deflate length repeat"));
        }
        both[at..at + repeat].fill(value);
        at += repeat;
    }
    if both[256] == 0 {
        return Err(PngError::Corrupt("deflate block without an end"));
    }
    Ok((
        Huffman::new(&both[..literals])?,
        Huffman::new(&both[literals..total])?,
    ))
}

/// Decodes the symbols of one Huffman-coded block into `out`, at most `limit` bytes in all.
fn coded_block(
    reader: &mut BitReader<'_>,
    out: &mut Vec<u8>,
    limit: usize,
    literals: &Huffman,
    distances: &Huffman,
) -> Result<(), PngError> {
    loop {
        let symbol = reader.symbol(literals)?;
        match symbol {
            0..=255 => {
                if out.len() >= limit {
                    return Err(PngError::Corrupt("more data than expected"));
                }
                out.push(u8::try_from(symbol).unwrap_or(0));
            }
            256 => return Ok(()),
            _ => {
                let &(base, bits) = LENGTHS
                    .get(usize::from(symbol - 257))
                    .ok_or(PngError::Corrupt("deflate length"))?;
                let length = usize::from(base) + reader.bits(bits)?;
                let code = usize::from(reader.symbol(distances)?);
                let &(base, bits) = DISTANCES
                    .get(code)
                    .ok_or(PngError::Corrupt("deflate distance"))?;
                let distance = usize::from(base) + reader.bits(bits)?;
                if distance > out.len() {
                    return Err(PngError::Corrupt("deflate distance"));
                }
                if out.len() + length > limit {
                    return Err(PngError::Corrupt("more data than expected"));
                }
                let from = out.len() - distance;
                for offset in 0..length {
                    out.push(out[from + offset]);
                }
            }
        }
    }
}

/// `data`, raw deflate, decompressed, and where it ended. More than `limit` bytes is an error.
pub(crate) fn inflate(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize), PngError> {
    let mut reader = BitReader {
        data,
        at: 0,
        bit: 0,
    };
    let mut out = Vec::with_capacity(limit.min(data.len().saturating_mul(8)));
    let mut fixed = None;
    loop {
        let last = reader.bit()? == 1;
        match reader.bits(2)? {
            0 => {
                // Stored: aligned on a byte, its length twice.
                if reader.bit != 0 {
                    reader.bit = 0;
                    reader.at += 1;
                }
                let header = data
                    .get(reader.at..reader.at + 4)
                    .ok_or(PngError::Truncated)?;
                let len = u16::from_le_bytes([header[0], header[1]]);
                if len != !u16::from_le_bytes([header[2], header[3]]) {
                    return Err(PngError::Corrupt("stored block length"));
                }
                let start = reader.at + 4;
                let block = data
                    .get(start..start + usize::from(len))
                    .ok_or(PngError::Truncated)?;
                if out.len() + block.len() > limit {
                    return Err(PngError::Corrupt("more data than expected"));
                }
                out.extend_from_slice(block);
                reader.at = start + usize::from(len);
            }
            1 => {
                let (literals, distances) = fixed.get_or_insert_with(Huffman::fixed);
                coded_block(&mut reader, &mut out, limit, literals, distances)?;
            }
            2 => {
                let (literals, distances) = dynamic_codes(&mut reader)?;
                coded_block(&mut reader, &mut out, limit, &literals, &distances)?;
            }
            _ => return Err(PngError::Corrupt("deflate block type")),
        }
        if last {
            break;
        }
    }
    let end = reader.at + usize::from(reader.bit > 0);
    Ok((out, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_comes_back_from_compression() {
        let mut varied = Vec::new();
        for index in 0_u32..20_000 {
            // Runs, repeats far apart and noise.
            varied.push(u8::try_from((index / 7) % 251).unwrap());
            if index % 97 == 0 {
                varied.extend_from_slice(b"repeated text, repeated text");
            }
            varied.push(u8::try_from(index.wrapping_mul(2_654_435_761) >> 24).unwrap());
        }
        for data in [
            Vec::new(),
            vec![0],
            vec![7; 100_000],
            b"abcabcabcabcabcabc".to_vec(),
            varied,
        ] {
            let compressed = compress(&data);
            let (back, end) = inflate(&compressed, data.len()).unwrap();
            assert_eq!(back, data);
            assert_eq!(end, compressed.len());
            // One byte less room than the data needs is refused.
            if !data.is_empty() {
                assert!(inflate(&compressed, data.len() - 1).is_err());
            }
        }
        // Long runs compress to almost nothing.
        assert!(compress(&vec![0; 100_000]).len() < 1_000);
    }

    #[test]
    fn stored_blocks_and_their_errors_are_read() {
        // A stored block: BFINAL, BTYPE 00, the length and its complement, the bytes.
        let stored = [1, 3, 0, 0xFC, 0xFF, b'a', b'b', b'c'];
        assert_eq!(inflate(&stored, 3).unwrap(), (b"abc".to_vec(), 8));
        assert!(inflate(&[1, 3, 0, 0, 0, b'a'], 3).is_err());
        // The reserved block type.
        assert!(inflate(&[0b111], 3).is_err());
    }

    #[test]
    fn dynamic_blocks_written_by_zlib_are_read() {
        // Text compressed by Python's zlib at level 9: one dynamic-code block.
        let text = include_bytes!("../tests/files/text.txt");
        let compressed = include_bytes!("../tests/files/text.deflate");
        assert_eq!((compressed[0] >> 1) & 3, 2, "a dynamic block");
        let (back, end) = inflate(compressed, text.len()).unwrap();
        assert_eq!(back, text);
        assert_eq!(end, compressed.len());
    }

    #[test]
    fn damaged_streams_are_refused_and_never_panic() {
        let text = include_bytes!("../tests/files/text.txt");
        for compressed in [
            compress(&text[..]),
            include_bytes!("../tests/files/text.deflate").to_vec(),
        ] {
            // Every prefix ends early.
            for cut in 0..compressed.len() {
                assert!(inflate(&compressed[..cut], text.len()).is_err(), "{cut}");
            }
            // Every flipped bit is refused or decodes to something else, within the limit.
            for at in 0..compressed.len() {
                for bit in 0..8 {
                    let mut broken = compressed.clone();
                    broken[at] ^= 1 << bit;
                    if let Ok((out, _)) = inflate(&broken, text.len()) {
                        assert!(out.len() <= text.len());
                    }
                }
            }
        }
    }
}
