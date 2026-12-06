//! Little-endian numbers and length-prefixed UTF-8 strings: the primitives every part of a
//! `.koebi` file is written with, read back with every length checked.

use super::FileError;

/// Appends values to a byte buffer.
#[derive(Debug, Default)]
pub(super) struct Writer {
    pub(super) bytes: Vec<u8>,
}

impl Writer {
    pub(super) fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub(super) fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    /// A length, which every count of a file fits in.
    pub(super) fn len(&mut self, len: usize) {
        self.u32(u32::try_from(len).unwrap_or(u32::MAX));
    }

    pub(super) fn str(&mut self, text: &str) {
        self.len(text.len());
        self.bytes.extend_from_slice(text.as_bytes());
    }

    pub(super) fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}

/// Reads values from a byte slice, refusing to read past its end.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub(super) const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The bytes not read yet.
    pub(super) fn rest(&self) -> usize {
        self.bytes.len() - self.at
    }

    pub(super) fn take(&mut self, len: usize) -> Result<&'a [u8], FileError> {
        let end = self.at.checked_add(len).ok_or(FileError::Truncated)?;
        let bytes = self.bytes.get(self.at..end).ok_or(FileError::Truncated)?;
        self.at = end;
        Ok(bytes)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], FileError> {
        let mut array = [0; N];
        array.copy_from_slice(self.take(N)?);
        Ok(array)
    }

    pub(super) fn u8(&mut self) -> Result<u8, FileError> {
        Ok(self.array::<1>()?[0])
    }

    pub(super) fn u16(&mut self) -> Result<u16, FileError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub(super) fn u32(&mut self) -> Result<u32, FileError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub(super) fn u64(&mut self) -> Result<u64, FileError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// A length, at most the bytes left: anything longer cannot be in the file.
    pub(super) fn len(&mut self) -> Result<usize, FileError> {
        let len = usize::try_from(self.u32()?).map_err(|_| FileError::Truncated)?;
        if len > self.rest() {
            return Err(FileError::Truncated);
        }
        Ok(len)
    }

    pub(super) fn str(&mut self) -> Result<&'a str, FileError> {
        let len = self.len()?;
        core::str::from_utf8(self.take(len)?)
            .map_err(|_| FileError::Damaged("text that is not UTF-8".to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_back_and_nothing_past_the_end() {
        let mut writer = Writer::default();
        writer.u8(7);
        writer.u16(0xBEEF);
        writer.u32(0xDEAD_BEEF);
        writer.u64(u64::MAX - 1);
        writer.str("Kœbi");
        let mut reader = Reader::new(&writer.bytes);
        assert_eq!(reader.u8().unwrap(), 7);
        assert_eq!(reader.u16().unwrap(), 0xBEEF);
        assert_eq!(reader.u32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(reader.u64().unwrap(), u64::MAX - 1);
        assert_eq!(reader.str().unwrap(), "Kœbi");
        assert_eq!(reader.rest(), 0);
        assert_eq!(reader.u8(), Err(FileError::Truncated));
        // A length beyond the data is refused before anything is read.
        let mut reader = Reader::new(&[200, 0, 0, 0, b'a']);
        assert_eq!(reader.str(), Err(FileError::Truncated));
        let mut reader = Reader::new(&[1, 0, 0, 0, 0xFF]);
        assert!(matches!(reader.str(), Err(FileError::Damaged(_))));
    }
}
