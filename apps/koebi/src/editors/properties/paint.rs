//! The Paint tab of a Properties editor ([`super`]): the paints of the active path object, in
//! three panels, each a rail of rows top first, as they paint.
//!
//! - **Fills** lists its fills (solid, pattern, instanced), **Strokes** its strokes: each by its
//!   color (a pattern or instanced fill by its icon) and its name. A click chooses one. The
//!   buttons beside the rail add one on top and remove the one chosen.
//! - **Paint Order** lists every paint: a drag moves one among all of them, a stroke under a
//!   fill as well. In Fills and Strokes, a drag moves one among its kind, the others keeping
//!   their places ([`ops::order_paints`]). A paint feeding the object twice shows once, at its
//!   top place, and what feeds its paints without being a paint not at all: both stay where
//!   they are.
//! - **A muted paint** (ADR 0034) is struck through and dimmed. The eye at its row's end mutes
//!   it or paints it again, keeping its links and values.
//! - **Each change is one undo step.** While a gesture runs, the rails wait.
//! - **Below Fills and Strokes**, the panel of the paint chosen in the rail ([`super::settings`]),
//!   as the rail settled it.

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::kinds::{fill, instanced_fill, pattern_fill, stroke};
use koebi_doc::{Document, NodeId, ops};
use koebi_i18n::{n_, tr};
use koebi_tokens::component;
use koebi_ui::{
    Align, Button, CollapsiblePanel, CollapsiblePanelState, DropPlace, ListDelegate, ListItem,
    ListOptions, ListSelection, ListState, PropertyGroup, Ui, WidgetId,
};

use super::{Stack, inset, settings};
use crate::editors::fields::Edits;
use crate::editors::inputs;
use crate::editors::placement::Editing;

/// The ids of a rail's parts, under its panel's.
pub(super) mod ids {
    /// The list.
    pub(in super::super) const LIST: u64 = 0;
    /// The button adding a paint.
    pub(in super::super) const ADD: u64 = 1;
    /// The button removing the paint chosen.
    pub(in super::super) const REMOVE: u64 = 2;
    /// The eyes at the rows' ends, under the list's id, then each row's key.
    pub(in super::super) const EYES: u64 = u64::from_le_bytes(*b"eyes\0\0\0\0");
}

/// A kind of paint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Paint {
    Fill,
    Stroke,
    Pattern,
    Instanced,
}

impl Paint {
    /// The kind of paint node `node` of `document` is, if it is one.
    fn of(document: &Document, node: NodeId) -> Option<Self> {
        let id = document.graph().node(node)?.kind().id();
        [
            (fill::KIND.id, Self::Fill),
            (stroke::KIND.id, Self::Stroke),
            (pattern_fill::KIND.id, Self::Pattern),
            (instanced_fill::KIND.id, Self::Instanced),
        ]
        .into_iter()
        .find_map(|(kind, paint)| (kind == id).then_some(paint))
    }
}

/// What a rail lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Rail {
    /// The fills, of every kind.
    Fills,
    /// The strokes.
    Strokes,
    /// Every paint.
    Order,
}

impl Rail {
    /// Whether it lists node `paint` of `document`: a paint of its kind.
    fn lists(self, document: &Document, paint: NodeId) -> bool {
        match (self, Paint::of(document, paint)) {
            (_, None) => false,
            (Self::Fills, Some(kind)) => kind != Paint::Stroke,
            (Self::Strokes, Some(kind)) => kind == Paint::Stroke,
            (Self::Order, Some(_)) => true,
        }
    }

    /// What its rail says when it lists nothing, to translate.
    const fn empty(self) -> &'static str {
        match self {
            Self::Fills => n_!("No fills"),
            Self::Strokes => n_!("No strokes"),
            Self::Order => n_!("No paints"),
        }
    }
}

/// The colors of the eyes at the rails' rows' ends, from the `component.properties.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Style {
    on: koebi_core::Color,
    hover: koebi_core::Color,
    off: koebi_core::Color,
}

impl Style {
    /// Reads the style from `design`.
    pub(super) fn resolve(design: &DesignSystem) -> Self {
        Self {
            on: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_DEFAULT),
            hover: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_HOVER),
            off: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_OFF),
        }
    }
}

/// What a Properties editor keeps of its rails between frames: each list's chosen row, its
/// drag and its scroll.
#[derive(Clone, Debug, Default)]
pub(super) struct Rails {
    fills: ListState,
    strokes: ListState,
    order: ListState,
}

impl Rails {
    /// The state of the list of `rail`.
    fn state(&mut self, rail: Rail) -> &mut ListState {
        match rail {
            Rail::Fills => &mut self.fills,
            Rail::Strokes => &mut self.strokes,
            Rail::Order => &mut self.order,
        }
    }

    /// The paint chosen in `rail` for `object`, a path object of `document`: its active row's,
    /// or its top paint of the rail's kind while none is, as the rail shows it.
    pub(super) fn chosen(&self, rail: Rail, document: &Document, object: NodeId) -> Option<NodeId> {
        let state = match rail {
            Rail::Fills => &self.fills,
            Rail::Strokes => &self.strokes,
            Rail::Order => &self.order,
        };
        let listed = |paint: &NodeId| rail.lists(document, *paint);
        let held = |paint: &NodeId| ops::paints(document, object).any(|held| held == *paint);
        (state.active().map(NodeId))
            .filter(|paint| listed(paint) && held(paint))
            .or_else(|| ops::paints(document, object).rev().find(listed))
    }
}

/// What a rail draws with besides its editor's edits: its style, and its rows, kept from frame
/// to frame for their allocation.
pub(super) struct Drawn<'a> {
    pub(super) style: Style,
    pub(super) items: &'a mut Vec<ListItem<'static>>,
}

/// Draws the eyes at the rows' ends and keeps the one clicked; lets every row drag before or
/// after another while no gesture runs.
struct Eyes<'a> {
    document: &'a Document,
    id: WidgetId,
    style: Style,
    is_idle: bool,
    clicked: Option<NodeId>,
}

impl ListDelegate for Eyes<'_> {
    fn can_drag(&self, _: u64) -> bool {
        self.is_idle
    }

    fn drop_at(&mut self, _: &[u64], place: DropPlace) -> Option<DropPlace> {
        match place {
            DropPlace::Before(_) | DropPlace::After(_) => Some(place),
            DropPlace::Into(_) | DropPlace::OnPreview(_) => None,
        }
    }

    fn row_end(&mut self, ui: &mut Ui<'_>, item: &ListItem<'_>, rect: Rect) -> f32 {
        let paint = NodeId(item.id);
        let Some(node) = (self.document.graph().node(paint)).filter(|node| node.kind().can_mute())
        else {
            return 0.0;
        };
        let side = ui.styles().list.row_height.min(rect.height());
        let slot = Rect::from_min_max(Vec2::new(rect.max.x - side, rect.min.y), rect.max);
        let id = self.id.with(item.id);
        let response = ui.interact(id, slot);
        let clicked = response.clicked && self.is_idle;
        // Drawn as the click leaves it: the change applies after the frame.
        let shown = node.is_muted() == clicked;
        let icon = if shown {
            koebi_icons::actions::EYE
        } else {
            koebi_icons::actions::EYE_CLOSED
        };
        let color = match (shown, response.hovered && self.is_idle) {
            (_, true) => self.style.hover,
            (true, false) => self.style.on,
            (false, false) => self.style.off,
        };
        let size = ui.styles().icon.size;
        let half = Vec2::splat(size * 0.5);
        ui.icon(
            Rect::from_min_max(slot.center() - half, slot.center() + half),
            icon,
            color,
        );
        ui.tooltip(id, tr("Shows or hides the paint, keeping it"), slot);
        if clicked {
            self.clicked = Some(paint);
        }
        side
    }
}

/// The row of `paint`, a paint of `document`, labeled by its kind as the Outliner's rows are:
/// its color, or its kind's icon; struck through and dimmed when it is muted. `None` for a
/// node that is no paint.
pub(super) fn row(document: &Document, paint: NodeId) -> Option<ListItem<'static>> {
    let graph = document.graph();
    let item = match Paint::of(document, paint)? {
        Paint::Fill => {
            let color = graph.typed::<fill::Fill>(paint)?.get(fill::COLOR);
            ListItem::new(paint.0, tr("Fill")).with_color(color.to_srgb())
        }
        Paint::Stroke => {
            let color = graph.typed::<stroke::Stroke>(paint)?.get(stroke::COLOR);
            ListItem::new(paint.0, tr("Stroke")).with_color(color.to_srgb())
        }
        Paint::Pattern => {
            ListItem::new(paint.0, tr("Pattern Fill")).with_icon(koebi_icons::view::TEXTURE)
        }
        Paint::Instanced => ListItem::new(paint.0, tr("Instanced Fill"))
            .with_icon(koebi_icons::view::BACKGROUND_DOT_SMALL),
    };
    let muted = graph.node(paint)?.is_muted();
    Some(item.with_dimmed(muted).with_struck(muted))
}

/// The panels of a rail and of the paint chosen in it, as a Properties editor keeps them: their
/// folds, and the chosen paint's menus and pickers.
pub(super) type RailPanels<'a> = (
    &'a mut CollapsiblePanelState,
    Option<(&'a mut CollapsiblePanelState, &'a mut inputs::States)>,
);

/// What the Paint tab draws with, of a Properties editor's own: the panels of its rails (Fills,
/// Strokes, Paint Order), the first two with the chosen paint's below, the rails' states, and
/// how their rows are drawn.
pub(super) struct Panels<'a> {
    /// Fills', Strokes' and Paint Order's.
    pub(super) kept: [RailPanels<'a>; 3],
    /// The rails' states.
    pub(super) rails: &'a mut Rails,
    /// How their rows are drawn.
    pub(super) drawn: Drawn<'a>,
}

impl Panels<'_> {
    /// Shows the tab's panels down `stack` for the path object `object`, under `id`: each rail,
    /// then the panel of the paint chosen in it, as the rail settled it.
    pub(super) fn show(
        self,
        ui: &mut Ui<'_>,
        (id, window): (WidgetId, Rect),
        stack: &mut Stack,
        editing: &mut Editing<'_>,
        object: NodeId,
    ) {
        use super::ids::{FILL, FILLS, ORDER, STROKE, STROKES};
        let Self {
            kept: [fills, strokes, order],
            rails,
            drawn: Drawn { style, items },
        } = self;
        let titled = [
            ((FILLS, Some(FILL)), tr("Fills"), Rail::Fills, fills),
            (
                (STROKES, Some(STROKE)),
                tr("Strokes"),
                Rail::Strokes,
                strokes,
            ),
            ((ORDER, None), tr("Paint Order"), Rail::Order, order),
        ];
        for ((part, chosen_part), title, kind, (state, chosen)) in titled {
            let rail_id = id.with(part);
            stack.panel(
                ui,
                CollapsiblePanel::new(rail_id, state, title),
                |ui, rect| {
                    let drawn = Drawn {
                        style,
                        items: &mut *items,
                    };
                    rail(
                        ui,
                        (rail_id, rect),
                        editing,
                        drawn,
                        (&mut *rails, kind, object),
                    )
                },
            );
            let Some((chosen_part, kept)) = chosen_part.zip(chosen) else {
                continue;
            };
            if let Some(paint) = rails.chosen(kind, editing.session.document(), object) {
                let at = (id.with(chosen_part), window);
                settings::panel(ui, at, stack, editing, kept, paint);
            }
        }
    }
}

/// The content of the panel of `rail` in `rect` for the path object `object`, editing it
/// through `editing`: its rows, top first, and beside them the buttons that add and remove one.
/// Returns its height.
fn rail(
    ui: &mut Ui<'_>,
    (id, rect): (WidgetId, Rect),
    editing: &mut Editing<'_>,
    drawn: Drawn<'_>,
    (rails, rail, object): (&mut Rails, Rail, NodeId),
) -> f32 {
    let Drawn { style, items } = drawn;
    let area = inset(ui, rect);
    let row_height = ui.styles().list.row_height;
    let has_buttons = rail != Rail::Order;
    let side = if has_buttons { row_height } else { 0.0 };
    let state = rails.state(rail);
    // The buttons first, at the top of the column beside the rail: the rows show what they did.
    if has_buttons {
        let column = Rect::from_min_max(
            Vec2::new(area.max.x - side, area.min.y),
            Vec2::new(area.max.x, area.min.y + side * 2.0),
        );
        buttons(ui, (id, column), editing, state, (rail, object));
    }
    let is_idle = editing.session.owner().is_none();
    let document = editing.session.document();
    // Top first, as they paint; a paint feeding the object twice shows once, at its top place.
    items.clear();
    for paint in ops::paints(document, object).rev() {
        if rail.lists(document, paint)
            && !items.iter().any(|item| item.id == paint.0)
            && let Some(item) = row(document, paint)
        {
            items.push(item);
        }
    }
    // The chosen row: the top one while none is, or the one chosen is gone.
    if (state.active()).is_none_or(|key| !items.iter().any(|item| item.id == key)) {
        choose(state, items.first().map(|item| item.id));
    }
    // As high as the buttons beside it at least.
    let shown = items.len().max(if has_buttons { 2 } else { 1 });
    let mut rows = PropertyGroup::new(ui, area);
    let block = rows.wide_block(row_height * shown as f32);
    let list = Rect::from_min_max(block.min, Vec2::new(block.max.x - side, block.max.y));
    let mut eyes = Eyes {
        document,
        id: id.with(ids::LIST).with(ids::EYES),
        style,
        is_idle,
        clicked: None,
    };
    let mut dropped = None;
    if items.is_empty() {
        let styles = ui.styles();
        let (font, color) = (styles.text.label.clone(), styles.text.secondary);
        let line = Rect::from_min_max(list.min, Vec2::new(list.max.x, list.min.y + row_height));
        ui.label(tr(rail.empty()), line, &font, color, Align::Start);
    } else {
        let options = ListOptions {
            selection: ListSelection::Single,
            drag: is_idle,
            secondary_selects: false,
            ..ListOptions::LIST
        };
        dropped = ui
            .list(id.with(ids::LIST), list, state, items, &options, &mut eyes)
            .dropped;
    }
    // An eye clicked shows as the click leaves it, a row dropped lands where it goes: the rows
    // follow the frame after, as the Outliner's.
    if let Some(paint) = eyes.clicked {
        let muted = (document.graph().node(paint)).is_some_and(koebi_doc::Node::is_muted);
        let step = if muted {
            n_!("Show Paint")
        } else {
            n_!("Hide Paint")
        };
        Edits::once(editing.session, step, |document| {
            ops::set_muted(document, paint, !muted)
        });
    }
    if let (Some(place), Some(&moved)) = (dropped, state.dragged().first()) {
        let order = moved_to(editing.session.document(), object, items, (moved, place));
        Edits::once(editing.session, n_!("Move Paint"), |document| {
            ops::order_paints(document, object, &order)
        });
    }
    rows.height()
}

/// Chooses the row of key `key` alone in `state`, or none.
fn choose(state: &mut ListState, key: Option<u64>) {
    state.clear_selection();
    state.set_active(key);
}

/// The order of `object`'s paints, bottom first, once the row of key `moved` among `items`
/// (top first) goes to `place`: the rail's paints take the places its rows held among all of
/// them, each at its top place, the others keeping theirs. Their order as it is when `place`
/// names no row of the rail.
pub(super) fn moved_to(
    document: &Document,
    object: NodeId,
    items: &[ListItem<'_>],
    (moved, place): (u64, DropPlace),
) -> Vec<NodeId> {
    let mut rail: Vec<u64> = (items.iter().map(|item| item.id))
        .filter(|key| *key != moved)
        .collect();
    let at = match place {
        DropPlace::Before(row) => rail.iter().position(|key| *key == row),
        DropPlace::After(row) => rail.iter().position(|key| *key == row).map(|at| at + 1),
        DropPlace::Into(_) | DropPlace::OnPreview(_) => None,
    };
    let Some(at) = at else {
        return ops::paints(document, object).collect();
    };
    rail.insert(at, moved);
    // Top first, as the rows: a paint's top place takes the next row, its others keep it.
    let mut taken = rail.iter().map(|key| NodeId(*key));
    let mut placed: Vec<NodeId> = Vec::with_capacity(rail.len());
    let mut order: Vec<NodeId> = ops::paints(document, object)
        .rev()
        .map(|paint| {
            let is_row = items.iter().any(|item| item.id == paint.0);
            if !is_row || placed.contains(&paint) {
                return paint;
            }
            placed.push(paint);
            taken.next().unwrap_or(paint)
        })
        .collect();
    order.reverse();
    order
}

/// The buttons in `column`, beside the rail: one adding a paint of `rail` on top of `object`'s,
/// chosen once added, then one removing the paint chosen in `state`.
fn buttons(
    ui: &mut Ui<'_>,
    (id, column): (WidgetId, Rect),
    editing: &mut Editing<'_>,
    state: &mut ListState,
    (rail, object): (Rail, NodeId),
) {
    let is_idle = editing.session.owner().is_none();
    let document = editing.session.document();
    let chosen = (state.active().map(NodeId))
        .filter(|paint| ops::paints(document, object).any(|held| held == *paint));
    let side = column.width();
    let square = |index: f32| {
        let top = column.min.y + side * index;
        Rect::from_min_max(
            Vec2::new(column.min.x, top),
            Vec2::new(column.max.x, top + side),
        )
    };
    let (add, remove) = match rail {
        Rail::Strokes => (n_!("Add Stroke"), n_!("Remove Stroke")),
        Rail::Fills | Rail::Order => (n_!("Add Fill"), n_!("Remove Fill")),
    };
    let (adds, removes) = (id.with(ids::ADD), id.with(ids::REMOVE));
    let at = square(0.0);
    let added = Button::new(adds)
        .icon(koebi_icons::interface::PLUS)
        .enabled(is_idle)
        .show(ui, at)
        .clicked;
    ui.tooltip(adds, tr(add), at);
    let at = square(1.0);
    let removed = Button::new(removes)
        .icon(koebi_icons::interface::MINUS)
        .enabled(is_idle && chosen.is_some())
        .show(ui, at)
        .clicked;
    ui.tooltip(removes, tr(remove), at);
    if added {
        let paint = Edits::once(editing.session, add, |document| match rail {
            Rail::Strokes => ops::add_stroke(document, object),
            Rail::Fills | Rail::Order => ops::add_fill(document, object),
        });
        if let Some(paint) = paint {
            choose(state, Some(paint.0));
        }
    }
    if removed && let Some(paint) = chosen {
        Edits::once(editing.session, remove, |document| {
            ops::remove_paint(document, object, paint)
        });
    }
}
