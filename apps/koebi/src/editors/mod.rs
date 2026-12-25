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
//! ([`picking`]).

mod blend_modes;
mod choices;
pub(crate) mod fields;
pub(crate) mod info;
mod inputs;
pub(crate) mod lengths;
mod mark_shapes;
mod node_names;
pub(crate) mod objects;
pub(crate) mod outliner;
pub(crate) mod picking;
pub(crate) mod placement;
pub(crate) mod properties;
pub(crate) mod saved;
pub(crate) mod timeline;
pub(crate) mod viewport;

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_i18n::tr;
use koebi_icons::IconId;
use koebi_ui::{BarLayout, EditorHost, ListItem, ListState, Ui, WidgetId};
use koebi_workspace::{EditorId, GRID, Orientation, Workspace};

use crate::canvas::CanvasViews;
use crate::document::DocumentState;
use crate::gallery::Gallery;
use crate::messages::Messages;
use timeline::Playhead;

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
}

impl EditorKind {
    /// Every kind, in the order of the editor type dropdown.
    pub(crate) const ALL: [Self; 6] = [
        Self::Gallery,
        Self::Viewport,
        Self::Outliner,
        Self::Properties,
        Self::Info,
        Self::Timeline,
    ];

    /// The titles of [`EditorKind::ALL`] in the current language, for the dropdown.
    pub(crate) fn titles() -> [&'static str; 6] {
        Self::ALL.map(Self::title)
    }

    /// The icons of [`EditorKind::ALL`], for the dropdown.
    pub(crate) const ICONS: [IconId; 6] = [
        koebi_icons::editors::GALLERY,
        koebi_icons::editors::VIEWPORT,
        koebi_icons::editors::OUTLINER,
        koebi_icons::editors::PROPERTIES,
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
        }
    }
}

/// An editor: its kind, and the state of each kind it has shown.
#[derive(Clone, Debug)]
pub(crate) struct Entry {
    id: EditorId,
    kind: EditorKind,
    viewport: viewport::View,
    outliner: outliner::View,
    info: ListState,
    timeline: timeline::View,
    properties: properties::View,
}

impl Entry {
    fn new(id: EditorId, kind: EditorKind) -> Self {
        Self {
            id,
            kind,
            viewport: viewport::View::default(),
            outliner: outliner::View::default(),
            info: ListState::new(),
            timeline: timeline::View::default(),
            properties: properties::View::default(),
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

/// What the editors show, and what they reuse from frame to frame.
#[derive(Debug)]
pub(crate) struct Content {
    /// The document the viewports show.
    pub(crate) document: DocumentState,
    pub(crate) gallery: Gallery,
    /// The messages the Info editors show.
    pub(crate) messages: Messages,
    /// The frames the timelines show, and the current one.
    pub(crate) playhead: Playhead,
    /// The rows of the list being drawn.
    items: Vec<ListItem<'static>>,
    /// The pages the viewport a synced Outliner follows shows, sorted.
    scope: Vec<koebi_doc::NodeId>,
    /// The eyedropper's session, which every window's viewports and Outliners pick for.
    pub(crate) picking: picking::Picking,
}

impl Content {
    pub(crate) fn new() -> Self {
        Self {
            document: DocumentState::new(),
            gallery: Gallery::new(),
            messages: Messages::new(),
            playhead: Playhead::new(),
            items: Vec::new(),
            scope: Vec::new(),
            picking: picking::Picking::default(),
        }
    }
}

/// The editors as the workspace view sees them, for one frame.
pub(crate) struct Host<'a> {
    pub(crate) editors: &'a mut Editors,
    pub(crate) content: &'a mut Content,
    /// The views of the document the window's viewports ask for.
    pub(crate) views: &'a mut CanvasViews,
    pub(crate) design: &'a mut DesignSystem,
    /// The window, where the editors' menus may open.
    pub(crate) window: Rect,
    /// [`EditorKind::titles`], read once a frame.
    pub(crate) titles: [&'static str; 6],
    /// The operation an editor's menu chose this frame, by its action's id: the window runs it
    /// after the frame as it runs a key's, and the Info editor says what it tells.
    pub(crate) operation: Option<&'static str>,
}

impl EditorHost for Host<'_> {
    fn title(&self, editor: EditorId) -> &str {
        self.editors.kind(editor).title()
    }

    fn kinds(&self) -> &[&str] {
        &self.titles
    }

    fn icon(&self, editor: EditorId) -> Option<IconId> {
        Some(self.editors.kind(editor).icon())
    }

    fn kind_icons(&self) -> &[IconId] {
        &EditorKind::ICONS
    }

    fn kind(&self, editor: EditorId) -> usize {
        let kind = self.editors.kind(editor);
        EditorKind::ALL
            .iter()
            .position(|candidate| *candidate == kind)
            .unwrap_or(0)
    }

    fn set_kind(&mut self, editor: EditorId, kind: usize) {
        if let Some(kind) = EditorKind::ALL.get(kind) {
            if self.editors.kind(editor) != *kind {
                // What it was drawing, moving or dragging ends with what it showed.
                let session = self.content.document.session_mut();
                for owner in gesture_owners(editor) {
                    session.cancel(owner);
                }
            }
            self.editors.set(editor, *kind);
        }
    }

    fn content(&mut self, ui: &mut Ui<'_>, editor: EditorId, rect: Rect) {
        let id = WidgetId::new("editor").with(u64::from(editor.get()));
        let waiting = self.editors.waiting();
        let shown = self.editors.scope(editor);
        let content = &mut *self.content;
        let entry = self.editors.entry(editor);
        let (mut picked, mut moved) = (None, false);
        let _scope = koebi_core::profile::scope(match entry.kind {
            EditorKind::Gallery => "editor.gallery",
            EditorKind::Outliner => "editor.outliner",
            EditorKind::Info => "editor.info",
            EditorKind::Viewport => "editor.viewport",
            EditorKind::Properties => "editor.properties",
            EditorKind::Timeline => "editor.timeline",
        });
        match entry.kind {
            EditorKind::Gallery => content.gallery.show(ui, self.design, rect, self.window),
            EditorKind::Outliner => {
                // The eyedropper's session picks on its rows, its bar working.
                content.picking.target(ui.window_rect(rect));
                let generation = content.document.generation();
                let created = content.document.created();
                let session = match shown {
                    // The pages the viewport synced with shows, as the window evaluates them.
                    Some(shown) => {
                        let (session, pages, _) = content.document.editing();
                        content.scope.clear();
                        content.scope.extend(
                            pages
                                .iter()
                                .filter(|page| page.bounds().intersects(shown))
                                .map(|page| page.page()),
                        );
                        content.scope.sort_unstable();
                        session
                    }
                    None => content.document.session_mut(),
                };
                let shown = outliner::Shown {
                    editor,
                    generation,
                    created,
                    session,
                    design: self.design,
                    pages: shown.is_some().then_some(content.scope.as_slice()),
                    window: self.window,
                    previews: &mut self.views.previews,
                    picking: &mut content.picking,
                };
                let outliner = &mut entry.outliner;
                match outliner::show(ui, id, rect, outliner, shown, &mut content.items) {
                    Some(viewport::Chosen::Zone(zone)) => content.document.set_zone(zone),
                    Some(viewport::Chosen::Operation(id)) => self.operation = Some(id),
                    None => {}
                }
            }
            EditorKind::Info => info::show(
                ui,
                id,
                rect,
                self.design,
                &mut content.messages,
                &mut entry.info,
                &mut content.items,
            ),
            EditorKind::Viewport => {
                // Over the canvas while an Outliner waits for the viewport to sync with: it
                // takes the press before the canvas's tools see it.
                if let Some(outliner) = waiting {
                    picked = Some((outliner, outliner::sync::target(ui, id, rect, self.design)));
                }
                // The eyedropper's session picks on its canvas.
                content.picking.target(ui.window_rect(rect));
                let before = entry.viewport.shown();
                let (page, generation, zone) = (
                    content.document.page(),
                    content.document.generation(),
                    content.document.zone(),
                );
                let (session, pages, marks) = content.document.editing();
                let shown = viewport::Shown {
                    editor,
                    page,
                    generation,
                    session,
                    pages,
                    marks,
                    zone,
                    window: self.window,
                    views: self.views,
                    picking: &mut content.picking,
                };
                match viewport::show(ui, id, rect, self.design, &mut entry.viewport, shown) {
                    Some(viewport::Chosen::Zone(zone)) => content.document.set_zone(zone),
                    Some(viewport::Chosen::Operation(id)) => self.operation = Some(id),
                    None => {}
                }
                moved = entry.viewport.shown() != before;
            }
            EditorKind::Properties => {
                let shown = properties::Shown {
                    editor,
                    session: content.document.session_mut(),
                    window: self.window,
                    items: &mut content.items,
                    previews: &mut self.views.previews,
                    picking: &mut content.picking,
                };
                if let Some(operation) =
                    properties::show(ui, id, rect, self.design, &mut entry.properties, shown)
                {
                    self.operation = Some(operation);
                }
            }
            EditorKind::Timeline => timeline::show(
                ui,
                id,
                rect,
                self.design,
                &mut content.playhead,
                &mut entry.timeline,
            ),
        }
        match picked {
            Some((outliner, outliner::sync::Picked::Sync)) => {
                self.editors
                    .entry(outliner)
                    .outliner
                    .sync_with(Some(editor));
                // The Outliner's bar showed it waiting this frame.
                ui.request_redraw_after(core::time::Duration::ZERO);
            }
            Some((outliner, outliner::sync::Picked::Cancel)) => {
                self.editors.entry(outliner).outliner.stop_waiting();
            }
            Some((_, outliner::sync::Picked::Nothing)) | None => {}
        }
        // An Outliner drawn before the viewport listed what it showed the frame before: even a
        // frame without input, as the last of an animated framing, draws once more for it.
        if moved && self.editors.synced_with(editor) {
            ui.request_redraw_after(core::time::Duration::ZERO);
        }
    }

    fn top_bar(&mut self, ui: &mut Ui<'_>, editor: EditorId, mut bar: BarLayout) {
        let id = WidgetId::new("editor").with(u64::from(editor.get()));
        let viewports = self.editors.shows_viewport();
        let entry = self.editors.entry(editor);
        match entry.kind {
            EditorKind::Viewport => {
                let edited = viewport::header::Edited {
                    editor,
                    document: &mut self.content.document,
                    design: self.design,
                    window: self.window,
                };
                viewport::top_bar(ui, id, &mut entry.viewport, &mut bar, edited);
            }
            EditorKind::Outliner => {
                // The eyedropper's session leaves its bar's tools working: it searches and
                // filters.
                self.content.picking.target(ui.window_rect(bar.remaining()));
                let outliner = &mut entry.outliner;
                let window = (self.window, viewports);
                outliner::bar::show(ui, id, outliner, &mut bar, self.design, window);
            }
            EditorKind::Properties => {
                let session = self.content.document.session();
                properties::top_bar(ui, id, &mut entry.properties, &mut bar, session);
            }
            EditorKind::Gallery | EditorKind::Info | EditorKind::Timeline => {}
        }
    }

    fn copied(&mut self, source: EditorId, editor: EditorId) {
        self.editors.copy(source, editor);
    }

    fn removed(&mut self, editors: &[EditorId]) {
        // What they were drawing, moving or dragging ends with them: the others may edit again.
        let session = self.content.document.session_mut();
        for owner in editors.iter().flat_map(|editor| gesture_owners(*editor)) {
            session.cancel(owner);
        }
        self.editors.remove(editors);
    }
}

/// The owners of the gestures `editor` runs, whatever kind it shows: what ends with what it
/// showed.
fn gesture_owners(editor: EditorId) -> impl Iterator<Item = koebi_doc::session::Owner> {
    viewport::owners(editor)
        .into_iter()
        .chain([properties::owner(editor)])
}

#[cfg(test)]
mod tests;
