//! CRC-32 (IEEE 802.3, ISO-HDLC): the checksum of PNG chunks, zip entries, Koebi's design state
//! and `.koebi` sections. Computed with a table, from one slice or from several in turn
//! ([`Crc32`]).

/// The reflected polynomial's table, one entry per byte value.
const TABLE: [u32; 256] = {
    let mut table = [0_u32; 256];
    let mut n: u32 = 0;
    while n < 256 {
        let mut c = n;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 == 1 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[n as usize] = c;
        n += 1;
    }
    table
};

/// A CRC-32 being computed over bytes given in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crc32(u32);

impl Default for Crc32 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32 {
    /// Nothing checked yet.
    pub const fn new() -> Self {
        Self(0xFFFF_FFFF)
    }

    /// Adds `bytes` after those given before.
    #[must_use]
    pub fn update(mut self, bytes: &[u8]) -> Self {
        for &byte in bytes {
            self.0 = TABLE[((self.0 ^ u32::from(byte)) & 0xFF) as usize] ^ (self.0 >> 8);
        }
        self
    }

    /// The checksum of every byte given.
    pub const fn finish(self) -> u32 {
        self.0 ^ 0xFFFF_FFFF
    }
}

/// The CRC-32 of `bytes`.
pub fn crc32(bytes: &[u8]) -> u32 {
    Crc32::new().update(bytes).finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_the_reference_values() {
        // The standard check value of CRC-32/ISO-HDLC, and a PNG chunk's.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        // In parts, the same.
        let parts = Crc32::new().update(b"1234").update(b"").update(b"56789");
        assert_eq!(parts.finish(), 0xCBF4_3926);
    }
}
