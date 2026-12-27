//! The document every editor shows and edits, its file, and its evaluation: one [`Evaluator`]
//! turns the graph into the programs of its pages the viewports draw, again only where the
//! graph changed.
//!
//! The document lives in a [`Session`] (ADR 0032): every editor edits it through operations,
//! with the mode, the selection and the edit context it shares. The context outlives
//! documents: a new or opened one keeps the pivot, snapping and tools.
//!
//! A document comes new (one page, in one of the [`PAGE_SIZES`]) or from a `.koebi` file
//! ([`koebi_doc::file`]), and is saved to its file atomically, the previous version kept as a
//! backup when the person wants one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use koebi_doc::eval::{Evaluator, Inspection, Program};
use koebi_doc::file::{self, DocumentFile, FileError, Issue, Meta, PreviewZone, Section};
use koebi_doc::ops;
use koebi_doc::{Document, NodeId, Session};
use koebi_geom::{Rect, Vector};
use koebi_i18n::n_;

use crate::canvas::{Previews, previews};
use crate::saved::{with_suffix, write_atomically};
use crate::selection::{Mark, SelectionMarks, SelectionOverlay, SelectionStyle};

/// Why a document could not be opened.
#[derive(Debug)]
pub(crate) enum OpenError {
    /// The file could not be read.
    Io(std::io::Error),
    /// What it holds is not a document this version can read.
    File(FileError),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::File(error) => write!(f, "{error}"),
        }
    }
}

/// The document open in the application, its file, and what draws it.
pub(crate) struct DocumentState {
    session: Session,
    evaluator: Evaluator,
    /// Where it is saved; `None` until its first save.
    path: Option<PathBuf>,
    /// What its file says about it.
    meta: Meta,
    /// What its preview shows.
    zone: PreviewZone,
    /// The preview zone changed since the document was made, opened or saved.
    zone_changed: bool,
    /// Its preview, as its file held it.
    preview: Option<Vec<u8>>,
    /// The sections of its file this version does not read, written back unchanged.
    kept: Vec<Section>,
    /// Advanced whenever another document takes its place: what shows it frames it anew.
    generation: u64,
    /// The program the viewports show: the document's, with the selection on top.
    overlay: SelectionOverlay,
    /// The selection's origins, parent lines and bounds.
    marks: SelectionMarks,
}

impl std::fmt::Debug for DocumentState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentState")
            .field("path", &self.path)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// Seconds since the Unix epoch, now.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// A pixel, in document units: a 1/96 inch.
const PX: f64 = 25.4 / 96.0;

/// The page sizes offered for a new document and by *Resize*, in document units, with their
/// names (messages to translate). The first, A4 landscape, is a new document's own.
pub(crate) const PAGE_SIZES: [(&str, Vector); 6] = [
    (n_!("A4 Landscape"), Vector::new(297.0, 210.0)),
    (n_!("A4 Portrait"), Vector::new(210.0, 297.0)),
    (n_!("1920 × 1080 px"), Vector::new(1920.0 * PX, 1080.0 * PX)),
    (n_!("1280 × 720 px"), Vector::new(1280.0 * PX, 720.0 * PX)),
    (
        n_!("Square, 1080 × 1080 px"),
        Vector::new(1080.0 * PX, 1080.0 * PX),
    ),
    (n_!("1080 × 1350 px"), Vector::new(1080.0 * PX, 1350.0 * PX)),
];

/// The size of a new document's page: A4 landscape.
pub(crate) const NEW_PAGE: Vector = PAGE_SIZES[0].1;

/// A new document: one page of `size` at the origin, nothing to undo. A size that cannot be a
/// page's (empty, or not finite) leaves it A4 landscape.
fn new_document(size: Vector) -> Document {
    let (mut document, new) = match ops::new_document() {
        Ok(made) => made,
        Err(error) => {
            // An empty document always takes a page: this is a defect, shown as one.
            koebi_core::error!("a new document has no page: {error:?}");
            return Document::new();
        }
    };
    if size != NEW_PAGE {
        // A resize that fails leaves the page as it was.
        match ops::resize_page(&mut document, new.page, size) {
            Ok(()) => document.reset_history(),
            Err(ops::OpError::Degenerate) => koebi_core::warn!(
                "a page cannot be {} × {}: A4 landscape instead",
                size.x,
                size.y
            ),
            Err(error) => koebi_core::error!("a new page cannot be resized: {error:?}"),
        }
    }
    document
}

impl DocumentState {
    /// A new document, never saved.
    pub(crate) fn new() -> Self {
        Self {
            session: Session::new(new_document(NEW_PAGE)),
            evaluator: Evaluator::new(),
            path: None,
            meta: Meta::default(),
            zone: PreviewZone::FirstPage,
            zone_changed: false,
            preview: None,
            kept: Vec::new(),
            generation: 0,
            overlay: SelectionOverlay::default(),
            marks: SelectionMarks::default(),
        }
    }

    /// Replaces the document with a new one, never saved, its page of `size` ([`NEW_PAGE`]
    /// for a new document's own).
    pub(crate) fn renew(&mut self, size: Vector) {
        let generation = self.generation + 1;
        let mut session = std::mem::take(&mut self.session);
        session.replace(new_document(size));
        *self = Self {
            session,
            generation,
            ..Self::new()
        };
    }

    /// Opens the document of the file `path` in place of this one; returns what reading could
    /// not use. On an error, this document stays.
    pub(crate) fn open(&mut self, path: &Path) -> Result<Vec<Issue>, OpenError> {
        let bytes = std::fs::read(path).map_err(OpenError::Io)?;
        let (opened, issues) = file::read(&bytes).map_err(OpenError::File)?;
        let DocumentFile {
            document,
            meta,
            zone,
            preview,
            kept,
        } = opened;
        let mut session = std::mem::take(&mut self.session);
        session.replace(document);
        *self = Self {
            session,
            evaluator: Evaluator::new(),
            path: Some(path.to_owned()),
            meta,
            zone,
            zone_changed: false,
            preview,
            kept,
            generation: self.generation + 1,
            overlay: SelectionOverlay::default(),
            marks: SelectionMarks::default(),
        };
        Ok(issues)
    }

    /// Saves the document to `path`, which becomes its file: atomically, the previous version
    /// kept as `<file>.bak` when `backup` is on, with `preview` as its preview when there is a
    /// new one (the previous one stays otherwise).
    pub(crate) fn save(
        &mut self,
        path: &Path,
        backup: bool,
        preview: Option<Vec<u8>>,
    ) -> std::io::Result<()> {
        // A change in progress is not saved half done: the save waits for it (it never
        // happens, a gesture holding the input).
        let Some(document) = self.session.document_mut() else {
            return Err(std::io::Error::other("a change is in progress"));
        };
        let document = std::mem::take(document);
        if preview.is_some() {
            self.preview = preview;
        }
        let now = now();
        let mut meta = self.meta.clone();
        if meta.created == 0 {
            meta.created = now;
        }
        meta.modified = now;
        env!("CARGO_PKG_VERSION").clone_into(&mut meta.application);
        meta.name = Self::stem(path);
        let saved = DocumentFile {
            document,
            meta,
            zone: self.zone,
            preview: self.preview.take(),
            kept: std::mem::take(&mut self.kept),
        };
        let bytes = file::write(&saved);
        let backup = backup.then(|| with_suffix(path, ".bak"));
        let written = write_atomically(path, &bytes, backup.as_deref());
        // The document stays whatever happened to the file.
        let DocumentFile {
            document,
            meta,
            preview,
            kept,
            ..
        } = saved;
        if let Some(slot) = self.session.document_mut() {
            *slot = document;
        }
        self.preview = preview;
        self.kept = kept;
        written?;
        self.meta = meta;
        self.path = Some(path.to_owned());
        if let Some(document) = self.session.document_mut() {
            document.mark_saved();
        }
        self.zone_changed = false;
        Ok(())
    }

    /// The name of a file: its name without the extension.
    fn stem(path: &Path) -> String {
        path.file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// What the preview shows, in document units, and the programs of the pages it shows: the
    /// page it names alone, or every page under a zone; `None` when the zone names no page of
    /// the document.
    pub(crate) fn preview_zone(&mut self) -> Option<(Rect, Vec<Arc<Program>>)> {
        let programs = self.evaluator.programs(self.session.document());
        let page = |program: &Arc<Program>| (program.bounds(), vec![Arc::clone(program)]);
        match self.zone {
            PreviewZone::FirstPage => programs.first().map(page),
            PreviewZone::Page(id) => programs
                .iter()
                .find(|program| program.page() == id)
                .map(page),
            PreviewZone::Rect(rect) => (!programs.is_empty()).then(|| (rect, programs.to_vec())),
        }
    }

    /// The preview its file held, or its last save made.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "shown by the systems' file browsers")
    )]
    pub(crate) fn preview(&self) -> Option<&[u8]> {
        self.preview.as_deref()
    }

    /// Where the document is saved, once it was.
    pub(crate) fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Its name: its file's, `None` until its first save.
    pub(crate) fn name(&self) -> Option<String> {
        self.path.as_deref().map(Self::stem)
    }

    /// What every window's drawing of the document depends on: it changes with any edit,
    /// selection and mode included, and when another document takes its place.
    pub(crate) const fn revision(&self) -> u64 {
        self.session.document().revision() + self.generation
    }

    /// The session editing the document.
    pub(crate) const fn session(&self) -> &Session {
        &self.session
    }

    /// What a viewport edits and shows: the session, the programs of the document's pages,
    /// and the selection's marks, borrowed together.
    pub(crate) fn editing(&mut self) -> (&mut Session, &[Arc<Program>], &[Mark]) {
        let pages = self.evaluator.programs(self.session.document());
        let marks = self.marks.of(self.session.document(), pages);
        (&mut self.session, pages, marks)
    }

    /// Gives the previews asked for this frame what they show, as the document evaluates
    /// them (an object's preview, a paint's vignette), and forgets those no row asked for. The
    /// document's changes are taken in once.
    pub(crate) fn previews(&mut self, previews: &mut Previews) {
        if !previews.any_wanted() {
            previews.programs(|_| Inspection::Nothing);
            return;
        }
        let mut previewer = self.evaluator.previewer(self.session.document());
        previews.programs(|asked| previews::give(&mut previewer, asked));
    }

    /// The session, for operations to edit the document.
    pub(crate) const fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// Whether it changed since it was made, opened or saved: its content, or its preview zone.
    pub(crate) fn is_changed(&self) -> bool {
        self.session.document().is_changed() || self.zone_changed
    }

    /// What the preview shows.
    pub(crate) fn zone(&self) -> PreviewZone {
        self.zone
    }

    /// Shows `zone` in the preview from the next save on: a change of the document.
    pub(crate) fn set_zone(&mut self, zone: PreviewZone) {
        if self.zone != zone {
            self.zone = zone;
            self.zone_changed = true;
        }
    }

    /// Advanced whenever another document takes this one's place.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// When the document was made, in seconds since the Unix epoch, as its file says: what tells
    /// it apart from others (the Outliner's saved folds are of it). `0` until its first save.
    pub(crate) fn created(&self) -> u64 {
        self.meta.created
    }

    /// The programs of the document's pages, in its order: evaluated again when the document
    /// changed, the same ones otherwise.
    #[cfg(test)]
    pub(crate) fn pages(&mut self) -> &[Arc<Program>] {
        self.evaluator.programs(self.session.document())
    }

    /// The programs the viewports show: the pages', with the selection's contours in `style`
    /// on top.
    pub(crate) fn shown_pages(&mut self, style: SelectionStyle) -> &[Arc<Program>] {
        let pages = self.evaluator.programs(self.session.document());
        let document = self.session.document();
        self.overlay.pages(
            pages,
            document.selection(),
            document.focus_revision(),
            style,
        )
    }

    /// The active page's program: the selection's page while the document shows it, else the
    /// first page's.
    pub(crate) fn active_page(&mut self) -> Option<&Arc<Program>> {
        let active = self.session.document().selection().page();
        active_of(self.evaluator.programs(self.session.document()), active)
    }

    /// The active page, in document units: where framing a page looks, and new objects go.
    pub(crate) fn page(&mut self) -> Option<Rect> {
        self.active_page().map(|page| page.bounds())
    }
}

/// The program of page `active` among `pages`, else the first page's.
pub(crate) fn active_of(pages: &[Arc<Program>], active: Option<NodeId>) -> Option<&Arc<Program>> {
    pages
        .iter()
        .find(|page| Some(page.page()) == active)
        .or_else(|| pages.first())
}

#[cfg(test)]
mod tests {
    use koebi_doc::Edit;
    use koebi_doc::ops::Shape;
    use koebi_geom::{Point, Vector};

    use super::*;

    fn directory(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("koebi-document-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_new_document_s_page_takes_the_size_asked_with_nothing_to_undo() {
        let mut state = DocumentState::new();
        let size = |state: &mut DocumentState| {
            let pages = state.pages();
            assert_eq!(pages.len(), 1);
            pages[0].size()
        };
        assert_eq!(size(&mut state), NEW_PAGE);
        for (_, asked) in PAGE_SIZES {
            state.renew(asked);
            assert!((size(&mut state) - asked).length() < 1e-9);
            assert!(!state.is_changed());
            assert_eq!(state.session().document().undo_labels().count(), 0);
        }
        // A size no page can have leaves it A4 landscape.
        state.renew(Vector::new(0.0, 210.0));
        assert_eq!(size(&mut state), NEW_PAGE);
        assert_eq!(state.session().document().undo_labels().count(), 0);
    }

    #[test]
    fn rows_get_an_object_s_preview_and_a_paint_s_vignette() {
        let mut state = DocumentState::new();
        let document = state.session().document();
        let page = ops::pages(document).next().expect("a page");
        let stack = ops::page_stack(document, page).expect("a stack");
        let square = state
            .session_mut()
            .run("Add", |document| {
                ops::add_shape(document, stack, Shape::Rectangle(Vector::new(10.0, 10.0)))
            })
            .unwrap();
        let fill = ops::paints(state.session().document(), square)
            .next()
            .expect("a shape comes with a fill");
        let mut previews = Previews::default();
        previews.begin_frame();
        let extent = koebi_core::Extent::new(32, 32);
        previews.show(square, extent);
        previews.show(fill, extent);
        state.previews(&mut previews);
        let preview = previews.program_of(square).expect("the square's preview");
        assert_eq!(preview.page(), square);
        let vignette = previews.program_of(fill).expect("the fill's vignette");
        assert_eq!(vignette.page(), fill);
        assert_eq!(vignette.size(), Vector::new(24.0, 24.0));
    }

    #[test]
    fn a_new_document_shows_its_a4_page_and_keeps_its_program() {
        let mut state = DocumentState::new();
        assert_eq!(
            state.page(),
            Some(Rect::new(Point::ORIGIN, Point::new(297.0, 210.0)))
        );
        let first = Arc::clone(&state.pages()[0]);
        let again = Arc::clone(&state.pages()[0]);
        // Unchanged, the document's program is not made again.
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(state.name(), None);
        assert!(!state.is_changed());
    }

    #[test]
    fn a_document_saved_opens_again_unchanged() {
        let dir = directory("save");
        let path = dir.join("Plan.koebi");
        let mut state = DocumentState::new();
        // A change: the page goes.
        let page = state
            .session()
            .document()
            .graph()
            .nodes()
            .next()
            .map(koebi_doc::Node::id);
        state
            .session_mut()
            .run("Change", |document| {
                document.apply(Edit::Rename {
                    node: page.unwrap(),
                    name: "Sheet".into(),
                })
            })
            .unwrap();
        assert!(state.is_changed());
        state.save(&path, true, None).unwrap();
        assert!(!state.is_changed());
        assert_eq!(state.name().as_deref(), Some("Plan"));
        assert_eq!(state.meta.name, "Plan");
        assert!(state.meta.created > 0);
        // Saved again, with a preview: the first version is the backup.
        state.save(&path, true, Some(vec![1, 2, 3])).unwrap();
        assert!(with_suffix(&path, ".bak").exists());
        let mut opened = DocumentState::new();
        let generation = opened.generation();
        let issues = opened.open(&path).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(opened.generation(), generation + 1);
        assert_eq!(
            opened.session().document().content(),
            state.session().document().content()
        );
        assert!(!opened.is_changed());
        assert_eq!(opened.path(), Some(path.as_path()));
        assert_eq!(opened.preview(), Some(&[1_u8, 2, 3][..]));
        let (zone, _) = opened.preview_zone().expect("the first page");
        assert_eq!(zone, Rect::new(Point::ORIGIN, Point::new(297.0, 210.0)));
        // A file that is not a document leaves the open one as it was.
        let other = dir.join("notes.koebi");
        std::fs::write(&other, b"not a document").unwrap();
        assert!(matches!(
            opened.open(&other),
            Err(OpenError::File(FileError::NotKoebi))
        ));
        assert_eq!(opened.path(), Some(path.as_path()));
        assert!(matches!(
            opened.open(&dir.join("missing.koebi")),
            Err(OpenError::Io(_))
        ));
        // A new preview zone is a change, which a save keeps.
        let zone = PreviewZone::Rect(Rect::new(Point::new(10.0, 10.0), Point::new(50.0, 40.0)));
        opened.set_zone(zone);
        assert!(opened.is_changed());
        assert_eq!(
            opened.preview_zone().map(|(rect, _)| rect),
            Some(Rect::new(Point::new(10.0, 10.0), Point::new(50.0, 40.0)))
        );
        opened.save(&path, false, None).unwrap();
        assert!(!opened.is_changed());
        let mut again = DocumentState::new();
        again.open(&path).unwrap();
        assert_eq!(again.zone(), zone);
        opened.renew(NEW_PAGE);
        assert_eq!(opened.path(), None);
        assert_eq!(opened.generation(), generation + 2);
        std::fs::remove_dir_all(&dir).ok();
    }
}
