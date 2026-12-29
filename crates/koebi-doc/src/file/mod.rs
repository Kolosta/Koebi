//! The `.koebi` file (ADR 0031): a versioned binary container of sections, each with its own
//! checksum, holding the document's graph as keyed records.
//!
//! - **Sections** of version 1:
//!   - `META`: the format and application versions, dates, name, module, and the document's
//!     setup: its units, color mode and print technique;
//!   - `GRPH` (required): the graph, its nodes, links and node groups;
//!   - `COLL`: the collections;
//!   - `SWAT`: the swatches, when there are any;
//!   - `PZON`: the zone the preview shows;
//!   - `PREV`: the preview, a PNG;
//!   - `VIEW` and any section this version does not know: kept, written back unchanged.
//! - **Reading** checks everything before handing a document over: the signature, the
//!   versions, the table, every length and checksum, unique ids. What it cannot use it reports
//!   ([`Issue`]): skipped fields, unknown kinds (kept as opaque nodes), links whose ends are
//!   gone, damaged optional sections. A damaged file is an error, never a crash.
//! - **Writing** gives the same bytes for the same content.
//!
//! The format is documented in `docs/development/koebi-file.md`.

mod bytes;
mod container;
mod content;
mod names;
mod record;
mod swatches;
mod values;

use std::fmt;

use koebi_geom::{Point, Rect};

use crate::Document;
use crate::graph::NodeId;
use crate::setup::{ColorMode, PrintTechnique, Setup, UnitSystem};
use container::{REQUIRED, RawSection};
use record::{Record, RecordWriter};
use values::skipped;

/// The extension of Koebi's documents.
pub const EXTENSION: &str = "koebi";

/// What a document's file says about it beside its content. Its setup, also in `META`, is
/// the document's own ([`Document::setup`]): it is undone with the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    /// The version of Koebi that wrote the file.
    pub application: String,
    /// When the document was made, in seconds since the Unix epoch.
    pub created: u64,
    /// When it was last saved, in seconds since the Unix epoch.
    pub modified: u64,
    /// Its name.
    pub name: String,
    /// The id of the module it was made in (ADR 0033): empty for the Classic mode, kept as it is
    /// by a version that does not have the module.
    pub module: String,
}

/// What the preview of a file shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum PreviewZone {
    /// The first page.
    #[default]
    FirstPage,
    /// A page, by its node.
    Page(NodeId),
    /// A rectangle, in document units.
    Rect(Rect),
}

/// A section of a file this version does not read, kept to be written back unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Its tag.
    pub tag: [u8; 4],
    /// Whether a reader that does not know it must refuse the file.
    pub required: bool,
    /// Its bytes.
    pub data: Vec<u8>,
}

/// A document as its file holds it.
#[derive(Clone, Debug, Default)]
pub struct DocumentFile {
    /// The document.
    pub document: Document,
    /// What the file says about it.
    pub meta: Meta,
    /// What its preview shows.
    pub zone: PreviewZone,
    /// Its preview, a PNG, if it has one.
    pub preview: Option<Vec<u8>>,
    /// The sections this version does not read, written back unchanged.
    pub kept: Vec<Section>,
}

/// Why a file could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileError {
    /// It is not a Koebi document.
    NotKoebi,
    /// It ends before what it announces.
    Truncated,
    /// A newer Koebi wrote it, in a container this version cannot read.
    NewerContainer(u16),
    /// A newer Koebi wrote it, with a section this version must understand and does not.
    NewerSection(String),
    /// A checksum fails, or what it holds cannot be.
    Damaged(String),
    /// It has no graph.
    MissingGraph,
    /// Reading it failed, for the reason given.
    Unreadable(String),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotKoebi => f.write_str("not a Koebi document"),
            Self::Truncated => f.write_str("the file is truncated"),
            Self::NewerContainer(version) => write!(
                f,
                "a newer version of Koebi wrote this file (container version {version})"
            ),
            Self::NewerSection(tag) => write!(
                f,
                "a newer version of Koebi wrote this file (required section {tag})"
            ),
            Self::Damaged(what) => write!(f, "the file is damaged: {what}"),
            Self::MissingGraph => f.write_str("the file holds no document"),
            Self::Unreadable(reason) => write!(f, "the file cannot be read: {reason}"),
        }
    }
}

impl std::error::Error for FileError {}

/// What reading a file could not use, while the document still opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// An optional section whose checksum fails, left out.
    DamagedSection(String),
    /// A field this version does not know, or knows with another type.
    SkippedField {
        /// Where it was.
        at: String,
        /// Its name.
        field: String,
    },
    /// A value naming a variant this version does not know: the field took its default.
    UnknownVariant {
        /// Where it was.
        at: String,
        /// The variant's id.
        id: String,
    },
    /// A node of a kind this version does not know, kept as an opaque node.
    UnknownKind(String),
    /// A link whose node or socket is gone, dropped.
    DroppedLink(u64),
    /// A collection member that is not a node of the document, dropped.
    DroppedMember {
        /// The collection.
        collection: u64,
        /// The missing node.
        node: u64,
    },
    /// A reference to what is no object of its graph (ADR 0042), emptied.
    DroppedReference {
        /// The node holding it.
        node: u64,
        /// What it referred to.
        object: u64,
    },
    /// A graph written in a newer format: what this version knows of it is read.
    NewerGraph(u64),
    /// Swatch nodes naming this swatch, which the document does not hold: they keep their
    /// color, following none.
    MissingSwatch(u64),
    /// A swatch whose color could not be read: it took the color its Swatch nodes kept, or
    /// black.
    SwatchColor(u64),
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DamagedSection(tag) => write!(f, "the damaged section {tag} was left out"),
            Self::SkippedField { at, field } => write!(f, "the field {field} of {at} was skipped"),
            Self::UnknownVariant { at, id } => {
                write!(f, "{at} named the unknown value {id}: its default was kept")
            }
            Self::UnknownKind(id) => {
                write!(f, "nodes of the unknown kind {id} were kept as they are")
            }
            Self::DroppedLink(id) => write!(f, "the link {id}, whose ends are gone, was dropped"),
            Self::DroppedMember { collection, node } => write!(
                f,
                "the missing node {node} was dropped from the collection {collection}"
            ),
            Self::DroppedReference { node, object } => write!(
                f,
                "the node {node} referred to {object}, which is no object of its graph: it refers to nothing"
            ),
            Self::NewerGraph(format) => {
                write!(f, "the graph was written in the newer format {format}")
            }
            Self::MissingSwatch(id) => write!(
                f,
                "Swatch nodes named the missing swatch {id}: they kept their color"
            ),
            Self::SwatchColor(id) => write!(
                f,
                "the color of the swatch {id} could not be read: it took its nodes' color, or black"
            ),
        }
    }
}

/// The sections this version writes, in the order it writes them.
const META: [u8; 4] = *b"META";
const GRPH: [u8; 4] = *b"GRPH";
const COLL: [u8; 4] = *b"COLL";
const SWAT: [u8; 4] = *b"SWAT";
const PZON: [u8; 4] = *b"PZON";
const PREV: [u8; 4] = *b"PREV";

/// The version of the `META` record's format.
const FORMAT: u64 = 1;

fn write_meta(meta: &Meta, setup: Setup) -> RecordWriter {
    let mut writer = RecordWriter::new();
    writer.uint("format", FORMAT);
    writer.text("application", &meta.application);
    writer.uint("created", meta.created);
    writer.uint("modified", meta.modified);
    writer.text("name", &meta.name);
    writer.text("module", &meta.module);
    writer.text("units", setup.units.name());
    writer.text("color-mode", setup.color_mode.name());
    writer.text("print-technique", setup.print_technique.name());
    writer
}

fn read_meta(record: &Record<'_>, issues: &mut Vec<Issue>) -> Result<(Meta, Setup), FileError> {
    let default = Meta::default();
    let text = |name: &str, default: &str| -> Result<String, FileError> {
        Ok(record.text(name)?.unwrap_or(default).to_owned())
    };
    let _format = record.uint("format")?;
    let meta = Meta {
        application: text("application", &default.application)?,
        created: record.uint("created")?.unwrap_or(0),
        modified: record.uint("modified")?.unwrap_or(0),
        name: text("name", &default.name)?,
        module: text("module", &default.module)?,
    };
    let setup = Setup {
        units: choice(record, "units", UnitSystem::from_name, issues)?,
        color_mode: choice(record, "color-mode", ColorMode::from_name, issues)?,
        print_technique: choice(record, "print-technique", PrintTechnique::from_name, issues)?,
    };
    skipped(record, "META", issues);
    Ok((meta, setup))
}

/// The choice the field `name` of `record` names, read by `from_name`. A file without it, as
/// older ones are, gives the default; a name this version does not know too, reported.
fn choice<T: Default>(
    record: &Record<'_>,
    name: &str,
    from_name: fn(&str) -> Option<T>,
    issues: &mut Vec<Issue>,
) -> Result<T, FileError> {
    let Some(id) = record.text(name)? else {
        return Ok(T::default());
    };
    Ok(from_name(id).unwrap_or_else(|| {
        issues.push(Issue::UnknownVariant {
            at: format!("META.{name}"),
            id: id.to_owned(),
        });
        T::default()
    }))
}

fn write_zone(zone: PreviewZone) -> RecordWriter {
    let mut writer = RecordWriter::new();
    match zone {
        PreviewZone::FirstPage => writer.text("zone", "first-page"),
        PreviewZone::Page(page) => {
            writer.text("zone", "page");
            writer.uint("page", page.0);
        }
        PreviewZone::Rect(rect) => {
            writer.text("zone", "rect");
            writer.floats("rect", &[rect.min.x, rect.min.y, rect.max.x, rect.max.y]);
        }
    }
    writer
}

fn read_zone(record: &Record<'_>, issues: &mut Vec<Issue>) -> Result<PreviewZone, FileError> {
    let zone = match record.text("zone")? {
        Some("page") => record.uint("page")?.map_or(PreviewZone::FirstPage, |page| {
            PreviewZone::Page(NodeId(page))
        }),
        Some("rect") => record
            .floats_n::<4>("rect")?
            .map_or(PreviewZone::FirstPage, |[x0, y0, x1, y1]| {
                PreviewZone::Rect(Rect::new(Point::new(x0, y0), Point::new(x1, y1)))
            }),
        _ => PreviewZone::FirstPage,
    };
    skipped(record, "PZON", issues);
    Ok(zone)
}

/// The bytes of `file`. The same content always gives the same bytes.
pub fn write(file: &DocumentFile) -> Vec<u8> {
    let (graph, collections, swatches, setup) = file.document.content();
    let meta = write_meta(&file.meta, setup).finish();
    let content = content::write_graph_section(graph).finish();
    let collections = content::write_collections(collections).finish();
    // Only a document with swatches has the section: one without reads the same either way.
    let swatches = (!swatches.is_empty()).then(|| swatches::write_swatches(swatches).finish());
    let zone = write_zone(file.zone).finish();
    let mut sections = vec![
        RawSection {
            tag: META,
            flags: 0,
            data: &meta,
        },
        RawSection {
            tag: GRPH,
            flags: REQUIRED,
            data: &content,
        },
        RawSection {
            tag: COLL,
            flags: 0,
            data: &collections,
        },
    ];
    if let Some(swatches) = &swatches {
        sections.push(RawSection {
            tag: SWAT,
            flags: 0,
            data: swatches,
        });
    }
    sections.push(RawSection {
        tag: PZON,
        flags: 0,
        data: &zone,
    });
    if let Some(preview) = &file.preview {
        sections.push(RawSection {
            tag: PREV,
            flags: 0,
            data: preview,
        });
    }
    for kept in &file.kept {
        if !sections.iter().any(|section| section.tag == kept.tag) {
            sections.push(RawSection {
                tag: kept.tag,
                flags: if kept.required { REQUIRED } else { 0 },
                data: &kept.data,
            });
        }
    }
    container::write(&sections)
}

/// The document `bytes` hold, and what reading could not use.
///
/// # Errors
///
/// A [`FileError`] for a file that is not a Koebi document, ends early, fails a checksum of a
/// required section, holds what cannot be (an id twice, a group used and missing), or comes
/// from a newer Koebi with a container or a required section this version cannot read.
pub fn read(bytes: &[u8]) -> Result<(DocumentFile, Vec<Issue>), FileError> {
    read_with(bytes, content::MIGRATIONS)
}

fn read_with(
    bytes: &[u8],
    migrations: &[content::Migration],
) -> Result<(DocumentFile, Vec<Issue>), FileError> {
    let mut issues = Vec::new();
    let sections = container::read(bytes, &mut issues)?;
    let section = |tag: [u8; 4]| sections.iter().find(|section| section.tag == tag);
    let graph_section = section(GRPH).ok_or(FileError::MissingGraph)?;
    let mut graph =
        content::read_graph(&Record::parse(graph_section.data)?, migrations, &mut issues)?;
    let collections = match section(COLL) {
        Some(found) => {
            content::read_collections(&Record::parse(found.data)?, &mut graph, &mut issues)?
        }
        None => crate::Collections::default(),
    };
    let (mut swatches, uncolored) = match section(SWAT) {
        Some(found) => {
            swatches::read_swatches(&Record::parse(found.data)?, &mut graph, &mut issues)?
        }
        None => (crate::Swatches::default(), Vec::new()),
    };
    swatches::follow(&mut graph, &mut swatches, &uncolored, &mut issues);
    let (meta, setup) = match section(META) {
        Some(found) => read_meta(&Record::parse(found.data)?, &mut issues)?,
        None => (Meta::default(), Setup::default()),
    };
    let zone = match section(PZON) {
        Some(found) => read_zone(&Record::parse(found.data)?, &mut issues)?,
        None => PreviewZone::FirstPage,
    };
    let preview = section(PREV).map(|found| found.data.to_vec());
    let mut kept = Vec::new();
    for other in &sections {
        if [META, GRPH, COLL, SWAT, PZON, PREV].contains(&other.tag) {
            continue;
        }
        let required = other.flags & REQUIRED != 0;
        if required {
            return Err(FileError::NewerSection(container::tag_name(other.tag)));
        }
        kept.push(Section {
            tag: other.tag,
            required,
            data: other.data.to_vec(),
        });
    }
    let file = DocumentFile {
        document: Document::restored(graph, collections, swatches, setup),
        meta,
        zone,
        preview,
        kept,
    };
    Ok((file, issues))
}

/// The preview `bytes` hold, read without the rest of the file: what a thumbnailer needs.
///
/// # Errors
///
/// A [`FileError`] for a file that is not a Koebi document, ends early, or whose preview fails
/// its checksum.
pub fn read_preview(bytes: &[u8]) -> Result<Option<&[u8]>, FileError> {
    container::find(bytes, PREV)
}

/// The preview of the file `reader` reads, which seeks to it through the section table and
/// reads nothing else: what a thumbnailer reading a large document from a stream needs.
///
/// # Errors
///
/// A [`FileError`] for a file that is not a Koebi document, ends early, cannot be read, or whose
/// preview fails its checksum.
pub fn read_preview_from(
    reader: &mut (impl std::io::Read + std::io::Seek),
) -> Result<Option<Vec<u8>>, FileError> {
    container::find_in(reader, PREV)
}

#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;
