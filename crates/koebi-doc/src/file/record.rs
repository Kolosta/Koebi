//! Keyed records: what every part of a `.koebi` file is made of (ADR 0031).
//!
//! A record is a list of fields, each a name, a type tag and a payload of known length:
//!
//! ```text
//! record := count u32, field × count, sorted by name
//! field  := name (u32 length, UTF-8), tag u8, length u32, payload
//! ```
//!
//! A reader takes the fields it knows by name and checks their tags. Fields it does not know,
//! or knows with another tag, are left unread: the caller reports them as skipped. A field it
//! expects and does not find takes its default. Writing sorts fields by name, so that the same
//! content always gives the same bytes.

use std::cell::Cell;

use super::FileError;
use super::bytes::{Reader, Writer};

/// The types of field payloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Tag {
    /// One byte, 0 or 1.
    Bool = 1,
    /// An `i64`.
    Int = 2,
    /// A `u64`: ids and counts.
    Uint = 3,
    /// An `f64`, by its bits.
    Float = 4,
    /// UTF-8 text, the whole payload.
    Text = 5,
    // 6 is kept for raw bytes, which no field holds yet.
    /// A nested record.
    Record = 7,
    /// Records: a count, then each with its length.
    List = 8,
    /// `f64`s, by their bits, the whole payload.
    Floats = 9,
    /// `u64`s, the whole payload.
    Uints = 10,
}

/// A record being written.
#[derive(Debug, Default)]
pub(super) struct RecordWriter {
    fields: Vec<(String, u8, Vec<u8>)>,
}

impl RecordWriter {
    pub(super) fn new() -> Self {
        Self::default()
    }

    fn put(&mut self, name: &str, tag: Tag, payload: Vec<u8>) {
        self.fields.push((name.to_owned(), tag as u8, payload));
    }

    pub(super) fn bool(&mut self, name: &str, value: bool) {
        self.put(name, Tag::Bool, vec![u8::from(value)]);
    }

    pub(super) fn int(&mut self, name: &str, value: i64) {
        self.put(name, Tag::Int, value.to_le_bytes().to_vec());
    }

    pub(super) fn uint(&mut self, name: &str, value: u64) {
        self.put(name, Tag::Uint, value.to_le_bytes().to_vec());
    }

    pub(super) fn float(&mut self, name: &str, value: f64) {
        self.put(name, Tag::Float, value.to_bits().to_le_bytes().to_vec());
    }

    pub(super) fn text(&mut self, name: &str, value: &str) {
        self.put(name, Tag::Text, value.as_bytes().to_vec());
    }

    pub(super) fn record(&mut self, name: &str, record: Self) {
        self.put(name, Tag::Record, record.finish());
    }

    pub(super) fn list(&mut self, name: &str, records: impl IntoIterator<Item = Self>) {
        let mut writer = Writer::default();
        let records: Vec<Vec<u8>> = records.into_iter().map(Self::finish).collect();
        writer.len(records.len());
        for record in &records {
            writer.len(record.len());
            writer.raw(record);
        }
        self.put(name, Tag::List, writer.bytes);
    }

    pub(super) fn floats(&mut self, name: &str, values: &[f64]) {
        let bytes = values
            .iter()
            .flat_map(|value| value.to_bits().to_le_bytes())
            .collect();
        self.put(name, Tag::Floats, bytes);
    }

    pub(super) fn uints(&mut self, name: &str, values: &[u64]) {
        let bytes = values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        self.put(name, Tag::Uints, bytes);
    }

    /// A field kept as it was read: a node of an unknown kind writes its fields back so.
    pub(super) fn raw(&mut self, name: &str, tag: u8, payload: &[u8]) {
        self.fields.push((name.to_owned(), tag, payload.to_vec()));
    }

    /// The record's bytes, its fields sorted by name. A name given twice keeps its first
    /// field.
    pub(super) fn finish(mut self) -> Vec<u8> {
        self.fields.sort_by(|a, b| a.0.cmp(&b.0));
        self.fields.dedup_by(|later, earlier| later.0 == earlier.0);
        let mut writer = Writer::default();
        writer.len(self.fields.len());
        for (name, tag, payload) in &self.fields {
            writer.str(name);
            writer.u8(*tag);
            writer.len(payload.len());
            writer.raw(payload);
        }
        writer.bytes
    }
}

/// A field as read: its name, tag and payload.
#[derive(Clone, Copy, Debug)]
pub(super) struct Field<'a> {
    pub(super) name: &'a str,
    pub(super) tag: u8,
    pub(super) payload: &'a [u8],
}

/// A record as read, which remembers the fields taken from it.
#[derive(Debug)]
pub(super) struct Record<'a> {
    fields: Vec<Field<'a>>,
    read: Vec<Cell<bool>>,
}

impl<'a> Record<'a> {
    /// Reads the record `bytes` hold, all of them.
    pub(super) fn parse(bytes: &'a [u8]) -> Result<Self, FileError> {
        let mut reader = Reader::new(bytes);
        let count = usize::try_from(reader.u32()?).map_err(|_| FileError::Truncated)?;
        // A field takes nine bytes at least: a count beyond them cannot be true.
        if count > reader.rest() / 9 {
            return Err(FileError::Truncated);
        }
        let mut fields: Vec<Field<'a>> = Vec::with_capacity(count);
        for _ in 0..count {
            let name = reader.str()?;
            let tag = reader.u8()?;
            let len = reader.len()?;
            let payload = reader.take(len)?;
            if fields.iter().any(|field| field.name == name) {
                return Err(FileError::Damaged(format!("the field {name} twice")));
            }
            fields.push(Field { name, tag, payload });
        }
        if reader.rest() != 0 {
            return Err(FileError::Damaged("bytes after a record".to_owned()));
        }
        let read = fields.iter().map(|_| Cell::new(false)).collect();
        Ok(Self { fields, read })
    }

    /// The field `name` if its tag is `tag`, marked read.
    fn take(&self, name: &str, tag: Tag) -> Option<&'a [u8]> {
        let at = self.fields.iter().position(|field| field.name == name)?;
        let field = self.fields[at];
        (field.tag == tag as u8).then(|| {
            self.read[at].set(true);
            field.payload
        })
    }

    fn fixed<const N: usize>(&self, name: &str, tag: Tag) -> Result<Option<[u8; N]>, FileError> {
        self.take(name, tag)
            .map(|payload| {
                <[u8; N]>::try_from(payload)
                    .map_err(|_| FileError::Damaged(format!("the field {name}'s size")))
            })
            .transpose()
    }

    pub(super) fn bool(&self, name: &str) -> Result<Option<bool>, FileError> {
        Ok(self.fixed::<1>(name, Tag::Bool)?.map(|[byte]| byte != 0))
    }

    pub(super) fn int(&self, name: &str) -> Result<Option<i64>, FileError> {
        Ok(self.fixed(name, Tag::Int)?.map(i64::from_le_bytes))
    }

    pub(super) fn uint(&self, name: &str) -> Result<Option<u64>, FileError> {
        Ok(self.fixed(name, Tag::Uint)?.map(u64::from_le_bytes))
    }

    pub(super) fn float(&self, name: &str) -> Result<Option<f64>, FileError> {
        Ok(self
            .fixed(name, Tag::Float)?
            .map(|bytes| f64::from_bits(u64::from_le_bytes(bytes))))
    }

    pub(super) fn text(&self, name: &str) -> Result<Option<&'a str>, FileError> {
        self.take(name, Tag::Text)
            .map(|payload| {
                core::str::from_utf8(payload)
                    .map_err(|_| FileError::Damaged(format!("the text of {name}")))
            })
            .transpose()
    }

    pub(super) fn record(&self, name: &str) -> Result<Option<Record<'a>>, FileError> {
        self.take(name, Tag::Record).map(Record::parse).transpose()
    }

    /// The records of the list `name`; none when it is missing.
    pub(super) fn list(&self, name: &str) -> Result<Vec<Record<'a>>, FileError> {
        let Some(payload) = self.take(name, Tag::List) else {
            return Ok(Vec::new());
        };
        let mut reader = Reader::new(payload);
        let count = usize::try_from(reader.u32()?).map_err(|_| FileError::Truncated)?;
        if count > reader.rest() / 8 {
            return Err(FileError::Truncated);
        }
        let mut records = Vec::with_capacity(count);
        for _ in 0..count {
            let len = reader.len()?;
            records.push(Record::parse(reader.take(len)?)?);
        }
        if reader.rest() != 0 {
            return Err(FileError::Damaged(format!("bytes after the list {name}")));
        }
        Ok(records)
    }

    pub(super) fn floats(&self, name: &str) -> Result<Option<Vec<f64>>, FileError> {
        self.take(name, Tag::Floats)
            .map(|payload| {
                if payload.len() % 8 != 0 {
                    return Err(FileError::Damaged(format!("the numbers of {name}")));
                }
                Ok(payload
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|bytes| f64::from_bits(u64::from_le_bytes(*bytes)))
                    .collect())
            })
            .transpose()
    }

    /// The `N` numbers of `name`; another count is no such field.
    pub(super) fn floats_n<const N: usize>(
        &self,
        name: &str,
    ) -> Result<Option<[f64; N]>, FileError> {
        Ok(self
            .floats(name)?
            .and_then(|values| <[f64; N]>::try_from(values).ok()))
    }

    pub(super) fn uints(&self, name: &str) -> Result<Option<Vec<u64>>, FileError> {
        self.take(name, Tag::Uints)
            .map(|payload| {
                if payload.len() % 8 != 0 {
                    return Err(FileError::Damaged(format!("the ids of {name}")));
                }
                Ok(payload
                    .as_chunks::<8>()
                    .0
                    .iter()
                    .map(|bytes| u64::from_le_bytes(*bytes))
                    .collect())
            })
            .transpose()
    }

    /// Every field, read or not, in name order.
    pub(super) fn fields(&self) -> impl Iterator<Item = Field<'a>> + '_ {
        self.fields.iter().copied()
    }

    /// The fields not read: unknown ones, or known with another type.
    pub(super) fn unread(&self) -> impl Iterator<Item = Field<'a>> + '_ {
        self.fields
            .iter()
            .zip(&self.read)
            .filter(|(_, read)| !read.get())
            .map(|(field, _)| *field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_read_back_by_name_whatever_their_order() {
        let mut inner = RecordWriter::new();
        inner.text("name", "inner");
        let mut writer = RecordWriter::new();
        writer.float("zeta", 0.1);
        writer.bool("alpha", true);
        writer.int("beta", -3);
        writer.uint("gamma", u64::MAX);
        writer.text("delta", "δ");
        writer.record("eta", inner);
        writer.list("theta", [RecordWriter::new(), RecordWriter::new()]);
        writer.floats("iota", &[1.5, -0.0]);
        writer.uints("kappa", &[7, 8]);
        let bytes = writer.finish();
        let record = Record::parse(&bytes).unwrap();
        // Sorted by name.
        let names: Vec<&str> = record.fields.iter().map(|field| field.name).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        assert_eq!(record.float("zeta").unwrap(), Some(0.1));
        assert_eq!(record.bool("alpha").unwrap(), Some(true));
        assert_eq!(record.int("beta").unwrap(), Some(-3));
        assert_eq!(record.uint("gamma").unwrap(), Some(u64::MAX));
        assert_eq!(record.text("delta").unwrap(), Some("δ"));
        let inner = record.record("eta").unwrap().unwrap();
        assert_eq!(inner.text("name").unwrap(), Some("inner"));
        assert_eq!(record.list("theta").unwrap().len(), 2);
        let floats = record.floats_n::<2>("iota").unwrap().unwrap();
        assert!(floats[1].is_sign_negative());
        assert_eq!(record.uints("kappa").unwrap(), Some(vec![7, 8]));
        assert_eq!(record.unread().count(), 0);
    }

    #[test]
    fn unknown_and_mistyped_fields_stay_unread_and_missing_ones_are_none() {
        let mut writer = RecordWriter::new();
        writer.int("count", 3);
        writer.text("future", "something new");
        let bytes = writer.finish();
        let record = Record::parse(&bytes).unwrap();
        // Read as text, the integer is not this field.
        assert_eq!(record.text("count").unwrap(), None);
        assert_eq!(record.float("missing").unwrap(), None);
        assert!(record.list("missing").unwrap().is_empty());
        let unread: Vec<&str> = record.unread().map(|field| field.name).collect();
        assert_eq!(unread, ["count", "future"]);
    }

    #[test]
    fn the_same_content_gives_the_same_bytes() {
        let make = |reverse: bool| {
            let mut writer = RecordWriter::new();
            let mut names = ["b", "a", "c"];
            if reverse {
                names.reverse();
            }
            for name in names {
                writer.text(name, name);
            }
            writer.finish()
        };
        assert_eq!(make(false), make(true));
    }

    #[test]
    fn damaged_records_are_refused() {
        let mut writer = RecordWriter::new();
        writer.text("name", "text");
        writer.list("items", [RecordWriter::new()]);
        let bytes = writer.finish();
        for cut in 0..bytes.len() {
            assert!(Record::parse(&bytes[..cut]).is_err(), "{cut}");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(Record::parse(&longer).is_err());
        // The same name twice.
        let mut twice = Writer::default();
        twice.len(2);
        for _ in 0..2 {
            twice.str("x");
            twice.u8(Tag::Bool as u8);
            twice.len(1);
            twice.u8(1);
        }
        assert!(Record::parse(&twice.bytes).is_err());
        // A huge count with no fields behind it.
        assert!(Record::parse(&[255, 255, 255, 255]).is_err());
    }
}
