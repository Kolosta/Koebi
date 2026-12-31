//! The Properties editor (#380): the document's active object, edited in panels. Every field edits
//! the graph through `koebi_doc::ops`, as the Outliner does: the editor keeps nothing of the
//! document besides.
//!
//! - **The tabs** in its top bar ([`tabs`]) choose what it shows: the Object tab, or for a
//!   path object the Modifiers or the Paint tab; or the Document tab, whatever is active.
//! - **The header** shows the active object's kind by its icon (and its tooltip), and its
//!   name, edited in place: one undo step once confirmed. An empty name, or the same, changes
//!   nothing.
//! - **The Object tab** ([`object`]) shows its *Transform*: the placement's fields that a
//!   Viewport's Item tab shows too ([`placement`](super::placement)), then *Apply Scale*. For
//!   a path object made by a path node, its *Curve* ([`curve`]): the object it takes its path
//!   from, then for its own points their subpaths' spline, order, weights and toggles. For an
//!   instance, its *Instance* ([`instance`]): its source, the parts
//!   of its placement it copies of the source's, and *Make Single*. Then its *Compositing*: its
//!   eye, its own opacity, its blend mode in its stack, and *Clip to First Child* for a group.
//! - **The Modifiers tab** ([`modifiers`]) shows its geometry modifiers, a panel each in the
//!   order they apply: *Add Modifier* above them, each header's eye, cross and grip to mute,
//!   remove and reorder one, its fields below.
//! - **The Paint tab** ([`paint`]) shows its *Fills*, its *Strokes* and their *Paint Order*:
//!   rails to choose, add, remove, mute and reorder them. Below each rail, the panel of the
//!   paint chosen in it ([`settings`]): its color, opacity, blend mode and what its kind has.
//! - **The Document tab** ([`document`]) shows how the document is set up: its *Units* and
//!   its *Color*, without the header.
//! - **Fields edit** as the sidebar's do ([`fields`](super::fields)): a drag is a gesture of the
//!   editor, kept as one undo step, which every viewport shows at once. While another editor's
//!   gesture runs, they wait for it as they are, inert ([`Ui::inert_while`]); what a link
//!   drives is dimmed.
//! - **Every Properties editor** edits the same object. Each keeps its own tab, its panels'
//!   folds (saved with the workspace, [`Saved`]), each tab's scroll position and its menus.
//!   Lengths count as the document is set up ([`lengths`](super::lengths)).
//! - **Nothing active**: the editor says so, but in the Document tab.

mod curve;
mod document;
mod header;
mod instance;
mod modifiers;
mod object;
mod paint;
mod picker;
mod tabs;

pub(crate) use tabs::Tab;

use header::{Name, header};

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_doc::session::Owner;
use koebi_doc::{NodeId, Session, ops, transforms};
use koebi_i18n::tr;
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    BarLayout, CollapsiblePanel, CollapsiblePanelState, ListItem, MenuState, Ui, WidgetId,
};
use koebi_workspace::EditorId;

use super::fields::Edits;
use super::inputs;
use super::objects::ObjectKind;
use super::paint::rail;
use super::panels::{Column, Stack};
use super::picking::Picking;
use super::placement::Editing;
use crate::canvas::Previews;
use crate::modules::Capabilities;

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
    /// The eyedropper's session, which its object rows start and read.
    pub(crate) picking: &'a mut Picking,
    /// What the document's module pins: its unit system or its color mode, which the Document
    /// tab shows without letting them change.
    pub(crate) capabilities: Capabilities,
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
    /// The Document tab's Units panel; its fields are under it.
    pub(super) const UNITS: u64 = 13;
    /// The Document tab's Color panel; its fields are under it.
    pub(super) const COLOR: u64 = 14;
}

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
    /// The Document tab's Units.
    Units,
    /// The Document tab's Color.
    Color,
}

impl Panel {
    /// How many there are.
    pub(crate) const COUNT: usize = 11;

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
        Self::Units,
        Self::Color,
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
            Self::Units => "units",
            Self::Color => "color",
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

/// One Properties editor's own state: its tab, its panels' folds, each tab's column (its scroll
/// position and the height of its content on the last frame), its rails, its menus, its fields'
/// gesture and its name's text.
#[derive(Clone, Debug)]
pub(crate) struct View {
    tab: Tab,
    panels: [CollapsiblePanelState; Panel::COUNT],
    columns: [Column; Tab::COUNT],
    rails: rail::Rails,
    modifiers: modifiers::Modifiers,
    fields: [inputs::States; 2],
    spline: MenuState,
    blend: MenuState,
    /// The Document tab's menus: the unit system's and the print technique's.
    setup: [MenuState; 2],
    /// The Instance panel's source.
    source: picker::PickerState,
    /// The Curve panel's object.
    path: picker::PickerState,
    edits: Edits,
    name: Name,
}

impl Default for View {
    fn default() -> Self {
        let mut view = Self {
            tab: Tab::Object,
            panels: [CollapsiblePanelState::new(true); Panel::COUNT],
            columns: [Column::default(); Tab::COUNT],
            rails: rail::Rails::default(),
            modifiers: modifiers::Modifiers::default(),
            fields: Default::default(),
            spline: MenuState::new(),
            blend: MenuState::new(),
            setup: [MenuState::new(), MenuState::new()],
            source: picker::PickerState::default(),
            path: picker::PickerState::default(),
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
/// session, or in the Document tab how its document is set up. Returns the operation a button
/// asks the window to run.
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
        picking,
        capabilities,
    } = shown;
    let owner = owner(editor);
    view.edits.begin_frame(session, owner);
    let margin = ui.whole_pixels(design.get(component::SIDE_PANEL_MARGIN_DEFAULT));
    let graph = session.document().graph();
    let active = session
        .selection()
        .active()
        .and_then(|object| transforms::local(graph, object).map(|local| (object, local)));
    let tab = view
        .tab
        .shown(session.document(), active.map(|(object, _)| object));
    if active.is_none() || tab == Tab::Document {
        // The name's field shows no more: an edit of it ended.
        view.name.editing = false;
        view.name.of = None;
    }
    let active = match active {
        Some(active) => Some(active),
        None if tab == Tab::Document => None,
        None => {
            let style = ui.styles();
            let (font, color) = (style.text.label.clone(), style.text.secondary);
            ui.paragraph(tr("No active object"), rect.inset(margin), &font, color);
            view.edits.end_frame(session, owner);
            return None;
        }
    };
    let mut chosen = None;
    let document = session.document();
    let has_path = active.is_some_and(|(object, _)| ops::path_data_of(document, object).is_some());
    let has_source = active.is_some_and(|(object, _)| ops::source_of(document, object).is_some());
    let style = rail::Style::resolve(design);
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
                units,
                color,
            ],
        columns,
        rails,
        modifiers,
        fields,
        spline,
        blend,
        setup: [unit_menu, print_menu],
        source,
        path,
        edits,
        name,
        ..
    } = view;
    let mut editing = Editing {
        session,
        owner,
        edits,
    };
    // Another gesture holds the document: the tab waits for it, drawn as it is.
    let is_waiting = !editing.session.may_edit(owner);
    let place = (id.with(ids::SCROLL), rect, margin);
    let mut content = |ui: &mut Ui<'_>, stack: &mut Stack| {
        // The active object's name, over its tabs.
        if let Some((object, _)) = active.filter(|_| tab != Tab::Document) {
            let row = ui.styles().property_group.row_height;
            let at = stack.take(row);
            header(ui, id.with(ids::NAME), at, &mut editing, name, object);
        }
        match (tab, active) {
            (Tab::Document, _) => {
                let title = tr("Units");
                stack.panel(
                    ui,
                    CollapsiblePanel::new(id.with(ids::UNITS), units, title),
                    |ui, rect| {
                        let at = (id.with(ids::UNITS), rect, window);
                        let is_pinned = capabilities.is_unit_pinned;
                        document::units(ui, at, (&mut editing, is_pinned), unit_menu)
                    },
                );
                let title = tr("Color");
                stack.panel(
                    ui,
                    CollapsiblePanel::new(id.with(ids::COLOR), color, title),
                    |ui, rect| {
                        let at = (id.with(ids::COLOR), rect, window);
                        let is_pinned = capabilities.is_color_mode_pinned;
                        document::color(ui, at, (&mut editing, is_pinned), print_menu)
                    },
                );
            }
            (_, None) => {}
            (Tab::Object, Some(active)) => {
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
                            let menus = (&mut *spline, &mut *path, &mut *picking);
                            curve::curve(ui, at, &mut editing, menus, active.0)
                        },
                    );
                }
                if has_source {
                    stack.panel(
                        ui,
                        CollapsiblePanel::new(id.with(ids::INSTANCE), instance, tr("Instance")),
                        |ui, rect| {
                            let at = (id.with(ids::INSTANCE), rect, window);
                            instance::instance(
                                ui,
                                at,
                                &mut editing,
                                (source, &mut *picking),
                                active.0,
                            )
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
            (Tab::Modifiers, Some(active)) => {
                let at = (
                    id.with(ids::MODIFIERS),
                    window,
                    modifiers::Style::resolve(design),
                );
                modifiers.show(ui, at, stack, &mut editing, (active.0, &mut *picking));
            }
            (Tab::Paint, Some(active)) => {
                let [fill_fields, stroke_fields] = fields;
                let tab = paint::Panels {
                    kept: [
                        (fills, Some((fill, fill_fields))),
                        (strokes, Some((stroke, stroke_fields))),
                        (order, None),
                    ],
                    rails,
                    drawn: rail::Drawn {
                        style,
                        items,
                        previews,
                        window,
                    },
                };
                tab.show(ui, (id, window), stack, &mut editing, active.0);
            }
        }
    };
    columns[tab.index()].show(ui, place, |ui, stack| {
        ui.inert_while(is_waiting, |ui| content(ui, stack));
    });
    view.edits.end_frame(session, owner);
    chosen
}

#[cfg(test)]
mod tests;
