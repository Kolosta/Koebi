//! The editors as the workspace view sees them ([`Host`]): each editor's title, icon and kind,
//! its content and its top bar drawn by its kind, its copies and its removal; and what they
//! show and reuse from frame to frame ([`Content`]).

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_icons::IconId;
use koebi_ui::{BarLayout, EditorHost, ListItem, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::timeline::Playhead;
use super::{
    EditorKind, Editors, fill_stroke, info, node_graph, outliner, picking, properties,
    strokes_fills, timeline, viewport,
};
use crate::canvas::CanvasViews;
use crate::document::DocumentState;
use crate::gallery::Gallery;
use crate::messages::Messages;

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
    pub(crate) titles: [&'static str; EditorKind::COUNT],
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
            EditorKind::Fill => "editor.fill",
            EditorKind::Stroke => "editor.stroke",
            EditorKind::StrokesAndFills => "editor.strokes_and_fills",
            EditorKind::NodeGraph => "editor.node_graph",
            EditorKind::Timeline => "editor.timeline",
        });
        match entry.kind {
            EditorKind::Gallery => content.gallery.show(ui, self.design, rect, self.window),
            EditorKind::Outliner => {
                // The eyedropper's session picks on its rows, its bar working.
                content.picking.target(ui.window_rect(rect));
                let generation = content.document.generation();
                let created = content.document.created();
                let capabilities = content.document.capabilities();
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
                    capabilities,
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
                let (page, generation, zone, capabilities) = (
                    content.document.page(),
                    content.document.generation(),
                    content.document.zone(),
                    content.document.capabilities(),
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
                    capabilities,
                };
                match viewport::show(ui, id, rect, self.design, &mut entry.viewport, shown) {
                    Some(viewport::Chosen::Zone(zone)) => content.document.set_zone(zone),
                    Some(viewport::Chosen::Operation(id)) => self.operation = Some(id),
                    None => {}
                }
                moved = entry.viewport.shown() != before;
            }
            EditorKind::Properties => {
                let capabilities = content.document.capabilities();
                let shown = properties::Shown {
                    editor,
                    capabilities,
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
            EditorKind::Fill | EditorKind::Stroke => {
                let shown = fill_stroke::Shown {
                    editor,
                    session: content.document.session_mut(),
                    window: self.window,
                    items: &mut content.items,
                    previews: &mut self.views.previews,
                };
                let (view, family) = if entry.kind == EditorKind::Fill {
                    (&mut entry.fill, koebi_doc::ops::PaintFamily::Fills)
                } else {
                    (&mut entry.stroke, koebi_doc::ops::PaintFamily::Strokes)
                };
                fill_stroke::show(ui, (id, rect), self.design, view, (shown, family));
            }
            EditorKind::StrokesAndFills => {
                let shown = fill_stroke::Shown {
                    editor,
                    session: content.document.session_mut(),
                    window: self.window,
                    items: &mut content.items,
                    previews: &mut self.views.previews,
                };
                let view = &mut entry.strokes_and_fills;
                strokes_fills::show(ui, (id, rect), self.design, view, shown);
            }
            EditorKind::NodeGraph => {
                let generation = content.document.generation();
                let shown = node_graph::Shown {
                    editor,
                    session: content.document.session_mut(),
                    generation,
                    window: self.window,
                    previews: &mut self.views.previews,
                    picking: &mut content.picking,
                };
                if let Some(operation) =
                    node_graph::show(ui, id, rect, self.design, &mut entry.node_graph, shown)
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
                    capabilities: self.content.document.capabilities(),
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
            EditorKind::NodeGraph => {
                let shown = (self.content.document.session_mut(), editor);
                node_graph::top_bar(ui, id, &mut entry.node_graph, &mut bar, shown);
            }
            EditorKind::Gallery
            | EditorKind::Info
            | EditorKind::Timeline
            | EditorKind::Fill
            | EditorKind::Stroke
            | EditorKind::StrokesAndFills => {}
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
    viewport::owners(editor).into_iter().chain([
        properties::owner(editor),
        fill_stroke::owner(editor),
        node_graph::owner(editor),
        node_graph::fields_owner(editor),
    ])
}
