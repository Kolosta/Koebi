//! The Properties editor (#380): the document's active object, edited in panels, as Blender's
//! Properties editor edits the active object. Every field edits the graph through
//! `koebi_doc::ops`, as the Outliner does: the editor keeps nothing of the document besides.
//!
//! - **The header** shows the active object's kind by its icon (and its tooltip), and its
//!   name, edited in place: one undo step once confirmed. An empty name, or the same, changes
//!   nothing.
//! - **The Object tab** ([`object`]) shows its *Transform*: the placement's fields that a
//!   Viewport's Item tab shows too ([`placement`](super::placement)), then *Apply Scale*. For
//!   a path object of its own points, its *Curve* ([`curve`]): its subpaths' spline, order,
//!   weights and toggles. For an instance, its *Instance* ([`instance`]): its source, the parts
//!   of its placement it copies of the source's, and *Make Single*. Then its *Compositing*: its
//!   eye, its own opacity, its blend mode in its stack, and *Clip to First Child* for a group.
//! - **Fields edit** as the sidebar's do ([`fields`](super::fields)): a drag is a gesture of the
//!   editor, kept as one undo step, which every viewport shows at once. While another editor's
//!   gesture runs, they are dimmed, and so is what a link drives.
//! - **Every Properties editor** edits the same object. Each keeps its own panels' folds, its
//!   scroll position and its menus. Lengths count in millimetres, the document's unit.
//! - **Nothing active**: the editor says so.

mod curve;
mod instance;
mod object;

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{NodeId, Session, ops, transforms};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    CollapsiblePanel, CollapsiblePanelState, MenuState, PropertyGroup, ScrollAxes, ScrollState,
    TextField, Ui, WidgetId,
};
use koebi_workspace::EditorId;

use super::fields::Edits;
use super::objects::ObjectKind;
use super::placement::Editing;

/// The owner of the gestures a Properties editor runs for `editor`: its fields' drags.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((4 << 32) | u64::from(editor.get()))
}

/// What a Properties editor shows and edits for one frame.
pub(crate) struct Shown<'a> {
    /// The editor showing it: whose gestures its fields run ([`owner`]).
    pub(crate) editor: EditorId,
    /// The session of the document shown.
    pub(crate) session: &'a mut Session,
    /// The window, which its menus open inside.
    pub(crate) window: Rect,
}

/// The ids of the parts of a Properties editor, under its own.
mod ids {
    /// The scroll area.
    pub(super) const SCROLL: u64 = 0;
    /// The name's field.
    pub(super) const NAME: u64 = 1;
    /// The Transform panel; its fields are under it.
    pub(super) const TRANSFORM: u64 = 2;
    /// The Compositing panel; its fields are under it.
    pub(super) const COMPOSITING: u64 = 3;
    /// The Curve panel; its fields are under it.
    pub(super) const CURVE: u64 = 4;
    /// The Instance panel; its fields are under it.
    pub(super) const INSTANCE: u64 = 5;
}

/// The name field's text: the active object's name while it is not edited.
#[derive(Clone, Debug, Default, PartialEq)]
struct Name {
    /// What the field shows.
    text: String,
    /// The object whose name it holds.
    of: Option<NodeId>,
    /// Whether the field was editing on the last frame: its text is then the user's.
    editing: bool,
}

/// One Properties editor's own state: its panels' folds, its scroll position and the height of
/// its content on the last frame, its menus, its fields' gesture and its name's text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    transform: CollapsiblePanelState,
    curve: CollapsiblePanelState,
    instance: CollapsiblePanelState,
    compositing: CollapsiblePanelState,
    scroll: ScrollState,
    height: f32,
    spline: MenuState,
    blend: MenuState,
    edits: Edits,
    name: Name,
}

impl Default for View {
    fn default() -> Self {
        Self {
            transform: CollapsiblePanelState::new(true),
            curve: CollapsiblePanelState::new(true),
            instance: CollapsiblePanelState::new(true),
            compositing: CollapsiblePanelState::new(true),
            scroll: ScrollState::new(),
            height: 0.0,
            spline: MenuState::new(),
            blend: MenuState::new(),
            edits: Edits::default(),
            name: Name::default(),
        }
    }
}

/// The rows of a property group inset by the panels' padding in `rect`.
fn group<'a>(ui: &Ui<'a>, rect: Rect) -> PropertyGroup<'a> {
    let padding = ui.styles().panel.padding;
    let inset = Rect::from_min_max(
        Vec2::new(rect.min.x + padding, rect.min.y),
        Vec2::new((rect.max.x - padding).max(rect.min.x + padding), rect.max.y),
    );
    PropertyGroup::new(ui, inset)
}

/// The height a panel lays its content out in: the content measures what it uses.
const UNBOUNDED: f32 = 1.0e6;

/// Panels stacked down a column, `gap` apart.
struct Stack {
    left: f32,
    right: f32,
    y: f32,
    gap: f32,
}

impl Stack {
    /// The rect of a block `height` high below the previous one, which it takes.
    fn take(&mut self, height: f32) -> Rect {
        let rect = Rect::from_min_max(
            Vec2::new(self.left, self.y),
            Vec2::new(self.right, self.y + height),
        );
        self.y += height + self.gap;
        rect
    }

    /// Shows `panel` below the previous one, `add` drawing its content.
    fn panel(
        &mut self,
        ui: &mut Ui<'_>,
        panel: CollapsiblePanel<'_>,
        add: impl FnOnce(&mut Ui<'_>, Rect) -> f32,
    ) {
        let at = Rect::from_min_max(
            Vec2::new(self.left, self.y),
            Vec2::new(self.right, self.y + UNBOUNDED),
        );
        self.y += panel.show(ui, at, add).height + self.gap;
    }
}

/// The icon of `object`'s kind and its name, as the header shows them: as the Outliner's rows
/// show them.
fn kind_of(session: &Session, object: NodeId) -> (IconId, &'static str) {
    let kind = ObjectKind::of(session.document(), object).unwrap_or(ObjectKind::Path);
    (kind.icon(), kind.name())
}

/// Draws a Properties editor of `view` in `rect`, editing the active object of `shown`'s
/// session. Returns the operation a button asks the window to run.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    design: &DesignSystem,
    view: &mut View,
    shown: Shown<'_>,
) -> Option<&'static str> {
    let Shown {
        editor,
        session,
        window,
    } = shown;
    let owner = owner(editor);
    view.edits.begin_frame(session, owner);
    let margin = ui.whole_pixels(design.get(component::SIDE_PANEL_MARGIN_DEFAULT));
    let graph = session.document().graph();
    let active = session
        .selection()
        .active()
        .and_then(|object| transforms::local(graph, object).map(|local| (object, local)));
    let Some(active) = active else {
        // The name's field shows no more: an edit of it ended.
        view.name.editing = false;
        view.name.of = None;
        let style = ui.styles();
        let (font, color) = (style.text.label.clone(), style.text.secondary);
        ui.paragraph(tr("No active object"), rect.inset(margin), &font, color);
        view.edits.end_frame(session, owner);
        return None;
    };
    let content = Vec2::new(rect.width(), view.height);
    let mut scroll = view.scroll;
    let mut chosen = None;
    let has_path =
        ops::path_of(session.document(), active.0).is_some_and(|path| !path.subpaths.is_empty());
    let has_source = ops::source_of(session.document(), active.0).is_some();
    let View {
        transform,
        curve,
        instance,
        compositing,
        spline,
        blend,
        edits,
        name,
        ..
    } = view;
    let mut editing = Editing {
        session,
        owner,
        edits,
    };
    let height = ui.scroll_area(
        id.with(ids::SCROLL),
        rect,
        &mut scroll,
        content,
        ScrollAxes::Vertical,
        |ui, area| {
            let top = area.origin.y;
            let mut stack = Stack {
                left: area.origin.x + margin,
                right: area.viewport.max.x - margin,
                y: top + margin,
                gap: ui.styles().collapsible_panel.gap,
            };
            let row = ui.styles().property_group.row_height;
            let at = stack.take(row);
            header(ui, id.with(ids::NAME), at, &mut editing, name, active.0);
            stack.panel(
                ui,
                CollapsiblePanel::new(id.with(ids::TRANSFORM), transform, tr("Transform")),
                |ui, rect| {
                    let id = id.with(ids::TRANSFORM);
                    let (height, asked) = object::transform(ui, (id, rect), &mut editing, active);
                    chosen = asked;
                    height
                },
            );
            if has_path {
                stack.panel(
                    ui,
                    CollapsiblePanel::new(id.with(ids::CURVE), curve, tr("Curve")),
                    |ui, rect| {
                        let at = (id.with(ids::CURVE), rect, window);
                        curve::curve(ui, at, &mut editing, spline, active.0)
                    },
                );
            }
            if has_source {
                stack.panel(
                    ui,
                    CollapsiblePanel::new(id.with(ids::INSTANCE), instance, tr("Instance")),
                    |ui, rect| {
                        let at = (id.with(ids::INSTANCE), rect);
                        instance::instance(ui, at, &mut editing, active.0)
                    },
                );
            }
            stack.panel(
                ui,
                CollapsiblePanel::new(id.with(ids::COMPOSITING), compositing, tr("Compositing")),
                |ui, rect| {
                    let at = (id.with(ids::COMPOSITING), rect, window);
                    object::compositing(ui, at, &mut editing, blend, active.0)
                },
            );
            // The same margin below the last panel as above the first.
            stack.y - stack.gap + margin - top
        },
    );
    view.scroll = scroll;
    if (height - view.height).abs() > 0.01 {
        // The scroll area took the last frame's height: the next frame scrolls the new one.
        ui.request_redraw_at(ui.input().time());
    }
    view.height = height;
    view.edits.end_frame(session, owner);
    chosen
}

/// The header in `rect`: the icon of `object`'s kind, and its name in a field that renames it.
fn header(
    ui: &mut Ui<'_>,
    id: WidgetId,
    rect: Rect,
    editing: &mut Editing<'_>,
    name: &mut Name,
    object: NodeId,
) {
    let named = editing
        .session
        .document()
        .graph()
        .node(object)
        .map_or("", |node| node.name.as_str());
    // The field shows the object's name, copied when it differs only, into the text's own
    // room: out of an edit, as a rename made elsewhere changes it; at once when another object
    // shows, an edit of the other's name going on over this one's.
    if name.of != Some(object) || (!name.editing && name.text != named) {
        name.text.clear();
        name.text.push_str(named);
        name.of = Some(object);
    }
    let (icon, kind) = kind_of(editing.session, object);
    let response = TextField::new(id, &mut name.text)
        .icon(icon)
        .enabled(editing.session.may_edit(editing.owner))
        .show(ui, rect);
    ui.tooltip(id, kind, rect);
    name.editing = response.editing;
    if response.confirmed() && name.of == Some(object) {
        let text = name.text.trim();
        let same = editing
            .session
            .document()
            .graph()
            .node(object)
            .is_some_and(|node| node.name == text);
        if !text.is_empty() && !same {
            Edits::once(editing.session, n_!("Rename"), |document| {
                ops::rename(document, object, text)
            });
        }
    }
}

#[cfg(test)]
mod tests;
