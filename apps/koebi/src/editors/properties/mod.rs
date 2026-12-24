//! The Properties editor (#380): the document's active object, edited in panels, as Blender's
//! Properties editor edits the active object. Every field edits the graph through
//! `koebi_doc::ops`, as the Outliner does: the editor keeps nothing of the document besides.
//!
//! - **The tabs** in its top bar ([`tabs`]) choose what it shows: the Object tab, or for a
//!   path object the Modifiers or the Paint tab.
//! - **The header** shows the active object's kind by its icon (and its tooltip), and its
//!   name, edited in place: one undo step once confirmed. An empty name, or the same, changes
//!   nothing.
//! - **The Object tab** ([`object`]) shows its *Transform*: the placement's fields that a
//!   Viewport's Item tab shows too ([`placement`](super::placement)), then *Apply Scale*. For
//!   a path object of its own points, its *Curve* ([`curve`]): its subpaths' spline, order,
//!   weights and toggles. For an instance, its *Instance* ([`instance`]): its source, the parts
//!   of its placement it copies of the source's, and *Make Single*. Then its *Compositing*: its
//!   eye, its own opacity, its blend mode in its stack, and *Clip to First Child* for a group.
//! - **The Modifiers tab** ([`modifiers`]) shows its geometry modifiers, a panel each in the
//!   order they apply: *Add Modifier* above them, each header's eye, cross and grip to mute,
//!   remove and reorder one, its fields below.
//! - **The Paint tab** ([`paint`]) shows its *Fills*, its *Strokes* and their *Paint Order*:
//!   rails to choose, add, remove, mute and reorder them. Below each rail, the panel of the
//!   paint chosen in it ([`settings`]): its color, opacity, blend mode and what its kind has.
//! - **Fields edit** as the sidebar's do ([`fields`](super::fields)): a drag is a gesture of the
//!   editor, kept as one undo step, which every viewport shows at once. While another editor's
//!   gesture runs, they are dimmed, and so is what a link drives.
//! - **Every Properties editor** edits the same object. Each keeps its own tab, its panels'
//!   folds (saved with the workspace, [`Saved`]), each tab's scroll position and its menus.
//!   Lengths count in millimetres, the document's unit.
//! - **Nothing active**: the editor says so.

mod curve;
mod instance;
mod modifiers;
mod object;
mod paint;
mod settings;
mod tabs;

pub(crate) use tabs::Tab;

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{NodeId, Session, ops, transforms};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    BarLayout, CollapsiblePanel, CollapsiblePanelState, ListItem, MenuState, PropertyGroup,
    ScrollAxes, ScrollState, TextField, Ui, WidgetId,
};
use koebi_workspace::EditorId;

use super::fields::Edits;
use super::inputs;
use super::objects::ObjectKind;
use super::placement::{Editing, Lengths};
use crate::canvas::Previews;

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
    /// The rows of its rails, the window's, kept from frame to frame for their allocation.
    pub(crate) items: &'a mut Vec<ListItem<'static>>,
    /// The previews the window's rows ask for: its rails' vignettes.
    pub(crate) previews: &'a mut Previews,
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
    /// The Fills panel; its rail is under it.
    pub(super) const FILLS: u64 = 6;
    /// The Strokes panel; its rail is under it.
    pub(super) const STROKES: u64 = 7;
    /// The Paint Order panel; its rail is under it.
    pub(super) const ORDER: u64 = 8;
    /// The tabs, in the top bar.
    pub(super) const TABS: u64 = 9;
    /// The chosen fill's panel; its fields are under it.
    pub(super) const FILL: u64 = 10;
    /// The chosen stroke's panel; its fields are under it.
    pub(super) const STROKE: u64 = 11;
    /// The Modifiers tab; its parts are under it.
    pub(super) const MODIFIERS: u64 = 12;
}

/// Lengths in millimetres, the document's unit, until the Document tab gives one.
const LENGTHS: Lengths = Lengths {
    unit: &koebi_core::expr::MILLIMETER,
    per_unit: 1.0,
    decimals: 2,
};

/// A panel of a Properties editor: what its fold is saved by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Panel {
    /// The Object tab's Transform.
    Transform,
    /// The Object tab's Curve.
    Curve,
    /// The Object tab's Instance.
    Instance,
    /// The Object tab's Compositing.
    Compositing,
    /// The Paint tab's Fills.
    Fills,
    /// The Paint tab's chosen fill.
    Fill,
    /// The Paint tab's Strokes.
    Strokes,
    /// The Paint tab's chosen stroke.
    Stroke,
    /// The Paint tab's Paint Order.
    Order,
}

impl Panel {
    /// How many there are.
    pub(crate) const COUNT: usize = 9;

    /// Every panel, in the order the tabs show them.
    pub(crate) const ALL: [Self; Self::COUNT] = [
        Self::Transform,
        Self::Curve,
        Self::Instance,
        Self::Compositing,
        Self::Fills,
        Self::Fill,
        Self::Strokes,
        Self::Stroke,
        Self::Order,
    ];

    /// Its stable name in saved files.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Transform => "transform",
            Self::Curve => "curve",
            Self::Instance => "instance",
            Self::Compositing => "compositing",
            Self::Fills => "fills",
            Self::Fill => "fill",
            Self::Strokes => "strokes",
            Self::Stroke => "stroke",
            Self::Order => "order",
        }
    }

    /// The panel saved as `key`.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|panel| panel.key() == key)
    }

    /// Its place in [`Self::ALL`]: what it keeps of its own is indexed by it.
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// Whether it starts open: all but Paint Order, which the rails above show in part.
    pub(crate) const fn starts_open(self) -> bool {
        !matches!(self, Self::Order)
    }
}

/// What a Properties editor keeps in the saved workspace: its tab, and which of its panels are
/// open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Saved {
    /// The tab it chose.
    pub(crate) tab: Tab,
    /// Whether each panel is open, by [`Panel::ALL`]'s order.
    pub(crate) open: [bool; Panel::COUNT],
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            tab: Tab::Object,
            open: Panel::ALL.map(Panel::starts_open),
        }
    }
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

/// One Properties editor's own state: its tab, its panels' folds, each tab's scroll position
/// and the height of its content on the last frame, its rails, its menus, its fields' gesture
/// and its name's text.
#[derive(Clone, Debug)]
pub(crate) struct View {
    tab: Tab,
    panels: [CollapsiblePanelState; Panel::COUNT],
    scrolls: [ScrollState; Tab::COUNT],
    heights: [f32; Tab::COUNT],
    rails: paint::Rails,
    modifiers: modifiers::Modifiers,
    fields: [inputs::States; 2],
    spline: MenuState,
    blend: MenuState,
    edits: Edits,
    name: Name,
}

impl Default for View {
    fn default() -> Self {
        let mut view = Self {
            tab: Tab::Object,
            panels: [CollapsiblePanelState::new(true); Panel::COUNT],
            scrolls: [ScrollState::new(); Tab::COUNT],
            heights: [0.0; Tab::COUNT],
            rails: paint::Rails::default(),
            modifiers: modifiers::Modifiers::default(),
            fields: Default::default(),
            spline: MenuState::new(),
            blend: MenuState::new(),
            edits: Edits::default(),
            name: Name::default(),
        };
        view.restore(Saved::default());
        view
    }
}

impl View {
    /// What it keeps in the saved workspace.
    pub(crate) fn saved(&self) -> Saved {
        Saved {
            tab: self.tab,
            open: self.panels.map(|panel| panel.is_open()),
        }
    }

    /// Takes back what `saved` kept: its panels at rest, open or folded.
    pub(crate) fn restore(&mut self, saved: Saved) {
        self.tab = saved.tab;
        self.panels = saved.open.map(CollapsiblePanelState::new);
    }
    /// Folds `panel` at once.
    #[cfg(test)]
    fn fold(&mut self, panel: Panel) {
        self.panels[panel.index()] = CollapsiblePanelState::new(false);
    }
}

/// `rect` inset by the panels' padding on both sides: where a panel's rows lie.
fn inset(ui: &Ui<'_>, rect: Rect) -> Rect {
    let padding = ui.styles().panel.padding;
    Rect::from_min_max(
        Vec2::new(rect.min.x + padding, rect.min.y),
        Vec2::new((rect.max.x - padding).max(rect.min.x + padding), rect.max.y),
    )
}

/// The rows of a property group inset by the panels' padding in `rect`.
fn group<'a>(ui: &Ui<'a>, rect: Rect) -> PropertyGroup<'a> {
    PropertyGroup::new(ui, inset(ui, rect))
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

/// The tabs of a Properties editor of `view` in its top bar `bar`, the active object of
/// `session`'s document choosing which show: a click chooses one.
pub(crate) fn top_bar(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    session: &Session,
) {
    let document = session.document();
    let active = session.selection().active();
    let shown = view.tab.shown(document, active);
    if let Some(tab) = tabs::show(ui, id.with(ids::TABS), bar, (document, active), shown) {
        view.tab = tab;
    }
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
        items,
        previews,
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
    let tab = view.tab.shown(session.document(), Some(active.0));
    let at = tab.index();
    let content = Vec2::new(rect.width(), view.heights[at]);
    let mut scroll = view.scrolls[at];
    let mut chosen = None;
    let has_path =
        ops::path_of(session.document(), active.0).is_some_and(|path| !path.subpaths.is_empty());
    let has_source = ops::source_of(session.document(), active.0).is_some();
    let style = paint::Style::resolve(design);
    let View {
        panels:
            [
                transform,
                curve,
                instance,
                compositing,
                fills,
                fill,
                strokes,
                stroke,
                order,
            ],
        rails,
        modifiers,
        fields,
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
            match tab {
                Tab::Object => {
                    stack.panel(
                        ui,
                        CollapsiblePanel::new(id.with(ids::TRANSFORM), transform, tr("Transform")),
                        |ui, rect| {
                            let id = id.with(ids::TRANSFORM);
                            let (height, asked) =
                                object::transform(ui, (id, rect), &mut editing, active);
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
                    let title = tr("Compositing");
                    stack.panel(
                        ui,
                        CollapsiblePanel::new(id.with(ids::COMPOSITING), compositing, title),
                        |ui, rect| {
                            let at = (id.with(ids::COMPOSITING), rect, window);
                            object::compositing(ui, at, &mut editing, blend, active.0)
                        },
                    );
                }
                Tab::Modifiers => {
                    let at = (
                        id.with(ids::MODIFIERS),
                        window,
                        modifiers::Style::resolve(design),
                    );
                    modifiers.show(ui, at, &mut stack, &mut editing, active.0);
                }
                Tab::Paint => {
                    let [fill_fields, stroke_fields] = fields;
                    let tab = paint::Panels {
                        kept: [
                            (fills, Some((fill, fill_fields))),
                            (strokes, Some((stroke, stroke_fields))),
                            (order, None),
                        ],
                        rails,
                        drawn: paint::Drawn {
                            style,
                            items,
                            previews,
                        },
                    };
                    tab.show(ui, (id, window), &mut stack, &mut editing, active.0);
                }
            }
            // The same margin below the last panel as above the first.
            stack.y - stack.gap + margin - top
        },
    );
    view.scrolls[at] = scroll;
    if (height - view.heights[at]).abs() > 0.01 {
        // The scroll area took the last frame's height: the next frame scrolls the new one.
        ui.request_redraw_at(ui.input().time());
    }
    view.heights[at] = height;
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
