//! The application's editors: what each area of the workspace shows.
//!
//! Each editor keeps a state for every kind it has shown: switching its type and back finds
//! it as it was. The gallery shows the component sheet; the [`viewport`] shows the document,
//! drawn by the canvas, on a camera that pans and zooms without limit; the [`outliner`] shows
//! it as a tree of rows and edits it; [`properties`] edits its active object in panels; the
//! other kinds are templates: [`info`] (on the list and tree view) and [`timeline`] (scrolling
//! both ways). What several editors share lies beside them: the [`fields`] that edit in undo
//! steps, the [`placement`]'s fields, what an object's kind shows ([`objects`]) and the
//! eyedropper picking an object for the Properties editor in every viewport and Outliner
//! ([`picking`]). The workspace [`presets`] are the layouts of editors a new document can
//! start in.

mod blend_modes;
mod choices;
pub(crate) mod fields;
mod fill_stroke;
#[cfg(test)]
pub(crate) mod golden;
mod host;
pub(crate) mod info;
mod inputs;
pub(crate) mod lengths;
mod mark_shapes;
pub(crate) mod navigation;
pub(crate) mod node_graph;
pub(crate) mod node_names;
mod object_field;
pub(crate) mod objects;
pub(crate) mod outliner;
mod paint;
mod panels;
pub(crate) mod picking;
pub(crate) mod placement;
pub(crate) mod pointer;
pub(crate) mod presets;
pub(crate) mod properties;
pub(crate) mod saved;
mod strokes_fills;
pub(crate) mod timeline;
pub(crate) mod viewport;

use koebi_i18n::tr;
use koebi_icons::IconId;
use koebi_ui::{ListItem, ListState};
use koebi_workspace::{EditorId, GRID, Orientation, Workspace};

pub(crate) use host::{Content, Host};

/// An empty vector of rows on the allocation of `items`: rows borrow the data they show for
/// one frame, the allocation stays from frame to frame.
#[allow(
    clippy::unnecessary_filter_map,
    reason = "the rows change lifetime: only an empty collect can give them a new one"
)]
fn recycle<'a>(items: Vec<ListItem<'_>>) -> Vec<ListItem<'a>> {
    // Collecting nothing from the vector's own iterator reuses its allocation.
    items.into_iter().filter_map(|_| None).collect()
}

/// What an editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum EditorKind {
    /// The component sheet and the token editor.
    Gallery,
    /// The canvas.
    Viewport,
    /// The tree of the document.
    Outliner,
    /// Messages.
    Info,
    /// Time.
    Timeline,
    /// The properties of the document's object.
    Properties,
    /// The fills of the selected path objects.
    Fill,
    /// The strokes of the selected path objects.
    Stroke,
    /// The paints of a path object as the one stack they paint in.
    StrokesAndFills,
    /// The document's graph itself: its nodes and links.
    NodeGraph,
}

impl EditorKind {
    /// Every kind, in the order of the editor type dropdown.
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Gallery,
        Self::Viewport,
        Self::Outliner,
        Self::Properties,
        Self::Fill,
        Self::Stroke,
        Self::StrokesAndFills,
        Self::NodeGraph,
        Self::Info,
        Self::Timeline,
    ];

    /// How many kinds there are.
    pub(crate) const COUNT: usize = 10;

    /// The titles of [`EditorKind::ALL`] in the current language, for the dropdown.
    pub(crate) fn titles() -> [&'static str; Self::COUNT] {
        Self::ALL.map(Self::title)
    }

    /// The icons of [`EditorKind::ALL`], for the dropdown.
    pub(crate) const ICONS: [IconId; Self::COUNT] = [
        koebi_icons::editors::GALLERY,
        koebi_icons::editors::VIEWPORT,
        koebi_icons::editors::OUTLINER,
        koebi_icons::editors::PROPERTIES,
        koebi_icons::editors::FILL,
        koebi_icons::editors::STROKE,
        koebi_icons::editors::STROKES_FILLS,
        koebi_icons::editors::NODE_GRAPH,
        koebi_icons::editors::INFO,
        koebi_icons::editors::TIMELINE,
    ];

    /// The icon shown before the editor's title, in its tab and the type dropdown.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::Gallery => koebi_icons::editors::GALLERY,
            Self::Viewport => koebi_icons::editors::VIEWPORT,
            Self::Outliner => koebi_icons::editors::OUTLINER,
            Self::Properties => koebi_icons::editors::PROPERTIES,
            Self::Fill => koebi_icons::editors::FILL,
            Self::Stroke => koebi_icons::editors::STROKE,
            Self::StrokesAndFills => koebi_icons::editors::STROKES_FILLS,
            Self::NodeGraph => koebi_icons::editors::NODE_GRAPH,
            Self::Info => koebi_icons::editors::INFO,
            Self::Timeline => koebi_icons::editors::TIMELINE,
        }
    }

    /// The title shown in the editor's tab and type dropdown.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Gallery => tr("Gallery"),
            Self::Viewport => tr("Viewport"),
            Self::Outliner => tr("Outliner"),
            Self::Info => tr("Info"),
            Self::Timeline => tr("Timeline"),
            Self::Properties => tr("Properties"),
            Self::Fill => tr("Fill"),
            Self::Stroke => tr("Stroke"),
            Self::StrokesAndFills => tr("Strokes & Fills"),
            Self::NodeGraph => tr("Node Graph"),
        }
    }
}

/// An editor: its kind, and the state of each kind it has shown.
///
/// The states lie on the heap, each in a box of its own: an entry stays a few pointers wide
/// whatever they hold (tens of kilobytes for some), so that making or copying one (an area
/// split) never puts them all on the stack at once, which a debug build would overflow (#411).
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    id: EditorId,
    kind: EditorKind,
    viewport: Box<viewport::View>,
    outliner: Box<outliner::View>,
    info: Box<ListState>,
    timeline: Box<timeline::View>,
    properties: Box<properties::View>,
    fill: Box<fill_stroke::View>,
    stroke: Box<fill_stroke::View>,
    strokes_and_fills: Box<strokes_fills::View>,
    node_graph: Box<node_graph::View>,
}

impl Entry {
    fn new(id: EditorId, kind: EditorKind) -> Self {
        Self {
            id,
            kind,
            viewport: Box::default(),
            outliner: Box::default(),
            info: Box::new(ListState::new()),
            timeline: Box::default(),
            properties: Box::default(),
            fill: Box::default(),
            stroke: Box::default(),
            strokes_and_fills: Box::default(),
            node_graph: Box::default(),
        }
    }
}

/// Every editor of the workspace.
#[derive(Clone, Debug, Default)]
pub(crate) struct Editors {
    entries: Vec<Entry>,
}

impl Editors {
    /// The kind of `editor`; editors the application never registered show as viewports.
    pub(crate) fn kind(&self, editor: EditorId) -> EditorKind {
        self.entries
            .iter()
            .find(|entry| entry.id == editor)
            .map_or(EditorKind::Viewport, |entry| entry.kind)
    }

    /// Sets the kind of `editor`; the states of its other kinds stay. An Outliner stops waiting
    /// for a viewport, and a viewport showing something else ends the syncs with it.
    pub(crate) fn set(&mut self, editor: EditorId, kind: EditorKind) {
        let entry = self.entry(editor);
        if entry.kind != kind {
            entry.outliner.stop_waiting();
        }
        entry.kind = kind;
        if kind != EditorKind::Viewport {
            self.end_syncs(&[editor]);
        }
    }

    /// Ends the syncs of the Outliners with `viewports`.
    fn end_syncs(&mut self, viewports: &[EditorId]) {
        for entry in &mut self.entries {
            if entry
                .outliner
                .synced()
                .is_some_and(|viewport| viewports.contains(&viewport))
            {
                entry.outliner.sync_with(None);
            }
        }
    }

    /// Whether the window has a viewport, which an Outliner may sync with.
    fn shows_viewport(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| entry.kind == EditorKind::Viewport)
    }

    /// Whether an Outliner of the window is synced with the viewport `editor`.
    fn synced_with(&self, editor: EditorId) -> bool {
        self.entries.iter().any(|entry| {
            entry.kind == EditorKind::Outliner && entry.outliner.synced() == Some(editor)
        })
    }

    /// The Outliner of the window waiting for a viewport to sync with.
    fn waiting(&self) -> Option<EditorId> {
        self.entries
            .iter()
            .find(|entry| entry.kind == EditorKind::Outliner && entry.outliner.waits())
            .map(|entry| entry.id)
    }

    /// What the viewport the Outliner `editor` is synced with showed of the document in its
    /// last frame; `None` when it is synced with none, or that one was not drawn yet.
    fn scope(&self, editor: EditorId) -> Option<koebi_geom::Rect> {
        let viewport = self
            .get(editor)
            .filter(|entry| entry.kind == EditorKind::Outliner)?
            .outliner
            .synced()?;
        self.get(viewport)
            .filter(|entry| entry.kind == EditorKind::Viewport)?
            .viewport
            .shown()
    }

    /// The entry of `editor`, if it has one.
    fn get(&self, editor: EditorId) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == editor)
    }

    /// The entry of `editor`, created as a viewport when missing.
    fn entry(&mut self, editor: EditorId) -> &mut Entry {
        let found = self.entries.iter().position(|entry| entry.id == editor);
        let index = found.unwrap_or(self.entries.len());
        if found.is_none() {
            self.entries.push(Entry::new(editor, EditorKind::Viewport));
        }
        &mut self.entries[index]
    }

    /// `editor` becomes a copy of `source`: its kind and the state of every kind.
    fn copy(&mut self, source: EditorId, editor: EditorId) {
        let mut copy = self.entry(source).clone();
        copy.id = editor;
        // The copy keeps the sync, but one Outliner at most waits for a viewport.
        copy.outliner.stop_waiting();
        *self.entry(editor) = copy;
    }

    fn remove(&mut self, editors: &[EditorId]) {
        self.entries.retain(|entry| !editors.contains(&entry.id));
        self.end_syncs(editors);
    }

    /// What `editor` is, to give it to another window's editors: its kind, and the state of every
    /// kind it showed.
    pub(crate) fn entry_of(&mut self, editor: EditorId) -> Entry {
        self.entry(editor).clone()
    }

    /// Forgets `editor`, which left for another window.
    pub(crate) fn remove_editor(&mut self, editor: EditorId) {
        self.remove(&[editor]);
    }

    /// `editor` becomes what `entry` was in another window: an Outliner leaves its sync, the
    /// viewport being the other window's.
    pub(crate) fn adopt(&mut self, editor: EditorId, mut entry: Entry) {
        entry.id = editor;
        entry.outliner.sync_with(None);
        *self.entry(editor) = entry;
    }
}

/// The workspace Koebi opens with: the gallery, the outliner, the properties and info on the
/// right, the timeline below.
pub(crate) fn default_workspace() -> (Workspace, Editors) {
    let mut workspace = Workspace::new();
    let mut editors = Editors::default();
    let Some((main, _)) = workspace.layout().areas().next() else {
        return (workspace, editors);
    };
    if let Some(editor) = workspace.stack(main).map(koebi_workspace::Stack::active) {
        editors.set(editor, EditorKind::Gallery);
    }
    let fraction = |numerator: u32, denominator: u32| GRID / denominator * numerator;
    let splits = [
        (
            main,
            Orientation::Vertical,
            fraction(18, 25),
            EditorKind::Outliner,
        ),
        (
            main,
            Orientation::Horizontal,
            fraction(4, 5),
            EditorKind::Timeline,
        ),
    ];
    let mut right = None;
    for (area, orientation, position, kind) in splits {
        if let Ok(split) = workspace.split(area, orientation, position, 1) {
            editors.set(split.editor, kind);
            right = right.or(Some(split.area));
        }
    }
    if let Some(right) = right
        && let Ok(split) = workspace.split(right, Orientation::Horizontal, fraction(15, 20), 1)
    {
        editors.set(split.editor, EditorKind::Info);
    }
    if let Some(right) = right
        && let Ok(split) = workspace.split(right, Orientation::Horizontal, fraction(7, 20), 1)
    {
        editors.set(split.editor, EditorKind::Properties);
    }
    (workspace, editors)
}

/// The workspace a new floating window opens with: one viewport.
pub(crate) fn default_floating() -> (Workspace, Editors) {
    let workspace = Workspace::new();
    let mut editors = Editors::default();
    if let Some(editor) = workspace.editors().next() {
        editors.set(editor, EditorKind::Viewport);
    }
    (workspace, editors)
}

#[cfg(test)]
mod tests;
