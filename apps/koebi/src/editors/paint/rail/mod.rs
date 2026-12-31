//! The rail of a path object's paints ([`super`]): its rows top first, as they paint, each by
//! the vignette of what it paints ([`koebi_doc::eval::Previewer::vignette`], its kind's icon
//! until the GPU drew it) and its name, on rows taller than a list's. A click chooses one.
//!
//! - **What it lists:** the fills (solid, pattern, instanced), the strokes, or every paint
//!   ([`Rail`]). A paint feeding the object twice shows once, at its top place, and what feeds
//!   its paints without being a paint not at all: both stay where they are.
//! - **What it edits:** the lead's paints, and with them those of the other path objects it is
//!   given ([`PaintTargets`]): the paints at the same place, of the same kind
//!   ([`koebi_doc::ops::paints_at`]). The buttons beside a rail of fills or strokes add one on
//!   top of each object's and remove the chosen one's place; a drag moves its place among its
//!   kind, the others keeping theirs ([`koebi_doc::ops::move_paints_at`]). A rail of every
//!   paint, the lead's alone, moves one among all of them, a stroke under a fill as well
//!   ([`koebi_doc::ops::order_paints`]); the stack's ([`Rail::Stack`]) has the buttons too,
//!   its first opening a menu of the paints it adds.
//! - **A muted paint** (ADR 0034) is struck through and dimmed. The eye at its row's end mutes
//!   it, with the paints at its place, or paints them again, keeping their links and values.
//! - **Each change is one undo step.** While a gesture runs, the rail waits.

use koebi_core::{Extent, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::kinds::{fill, instanced_fill, pattern_fill, stroke};
use koebi_doc::ops::{self, NewPaint, OpError, PaintPlace, PaintTargets};
use koebi_doc::{Document, NodeId};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    Align, DropPlace, ItemPreview, ListDelegate, ListItem, ListOptions, ListSelection, ListState,
    MenuState, PropertyGroup, Ui, WidgetId,
};

use crate::canvas::Previews;
use crate::editors::fields::Edits;
use crate::editors::panels::inset;
use crate::editors::placement::Editing;

mod buttons;

/// The ids of a rail's parts, under its panel's.
pub(crate) mod ids {
    /// The list.
    pub(crate) const LIST: u64 = 0;
    /// The button adding a paint.
    pub(crate) const ADD: u64 = 1;
    /// The button removing the paint chosen.
    pub(crate) const REMOVE: u64 = 2;
    /// The menu of the paints the stack's button adds, under that button's id.
    pub(crate) const MENU: u64 = 3;
    /// The eyes at the rows' ends, under the list's id, then each row's key.
    pub(crate) const EYES: u64 = u64::from_le_bytes(*b"eyes\0\0\0\0");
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

    /// Its name, to translate, and its kind's icon, as its rows show them.
    const fn look(self) -> (&'static str, IconId) {
        match self {
            Self::Fill => (n_!("Fill"), koebi_icons::tools::COLORIZE),
            Self::Stroke => (n_!("Stroke"), koebi_icons::tools::DRAW),
            Self::Pattern => (n_!("Pattern Fill"), koebi_icons::view::TEXTURE),
            Self::Instanced => (
                n_!("Instanced Fill"),
                koebi_icons::view::BACKGROUND_DOT_SMALL,
            ),
        }
    }
}

impl From<NewPaint> for Paint {
    fn from(paint: NewPaint) -> Self {
        match paint {
            NewPaint::Fill => Self::Fill,
            NewPaint::InstancedFill => Self::Instanced,
            NewPaint::Stroke => Self::Stroke,
        }
    }
}

/// What a rail lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rail {
    /// The fills, of every kind.
    Fills,
    /// The strokes.
    Strokes,
    /// Every paint, without buttons: the Properties editor's Paint Order, beside its rails of
    /// fills and strokes.
    Order,
    /// Every paint, with the buttons adding any paint and removing the one chosen: the
    /// Strokes & Fills editor's.
    Stack,
}

impl Rail {
    /// Whether it lists node `paint` of `document`: a paint of its kind.
    fn lists(self, document: &Document, paint: NodeId) -> bool {
        match (self, Paint::of(document, paint)) {
            (_, None) => false,
            (Self::Fills, Some(kind)) => kind != Paint::Stroke,
            (Self::Strokes, Some(kind)) => kind == Paint::Stroke,
            (Self::Order | Self::Stack, Some(_)) => true,
        }
    }

    /// What its rail says when it lists nothing, to translate.
    const fn empty(self) -> &'static str {
        match self {
            Self::Fills => n_!("No fills"),
            Self::Strokes => n_!("No strokes"),
            Self::Order | Self::Stack => n_!("No paints"),
        }
    }

    /// The paint its button adds; `None` for a rail of every paint, whose button, if it has
    /// one, opens a menu of them.
    const fn added(self) -> Option<NewPaint> {
        match self {
            Self::Fills => Some(NewPaint::Fill),
            Self::Strokes => Some(NewPaint::Stroke),
            Self::Order | Self::Stack => None,
        }
    }

    /// Whether the buttons adding and removing paints stand beside it.
    const fn has_buttons(self) -> bool {
        !matches!(self, Self::Order)
    }

    /// Whether it lists every paint, a drag moving one among all of them.
    const fn is_every_paint(self) -> bool {
        matches!(self, Self::Order | Self::Stack)
    }
}

/// The rails' rows' height, their gaps and the colors of the eyes at their rows' ends, from
/// the `component.properties.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    on: koebi_core::Color,
    hover: koebi_core::Color,
    off: koebi_core::Color,
    row_height: f32,
    /// Between a rail and the column of buttons beside it.
    gap: f32,
    /// Between two buttons of that column.
    buttons_gap: f32,
}

impl Style {
    /// Reads the style from `design`.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            on: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_DEFAULT),
            hover: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_HOVER),
            off: design.get(component::PROPERTIES_PAINT_TOGGLE_COLOR_OFF),
            row_height: design.get(component::PROPERTIES_PAINT_ROW_HEIGHT_DEFAULT),
            gap: design.get(component::PROPERTIES_PAINT_RAIL_GAP_DEFAULT),
            buttons_gap: design.get(component::PROPERTIES_PAINT_BUTTONS_GAP_DEFAULT),
        }
    }
}

/// What an editor keeps of its rails between frames: each list's chosen row, its drag and its
/// scroll, and the menu of the paints the stack adds. Paint Order and the stack share a list's
/// state: no editor shows both.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rails {
    fills: ListState,
    strokes: ListState,
    order: ListState,
    adding: MenuState,
}

impl Rails {
    /// Closes the menu of the paints the stack adds: an editor no longer showing its stack
    /// closes it, not to open again when it shows one.
    pub(crate) fn close_menu(&mut self) {
        self.adding.close();
    }

    /// Whether the menu of the paints the stack adds is open.
    #[cfg(test)]
    pub(crate) fn is_adding(&self) -> bool {
        self.adding.is_open()
    }

    /// The state of the list of `rail`.
    fn state(&mut self, rail: Rail) -> &mut ListState {
        match rail {
            Rail::Fills => &mut self.fills,
            Rail::Strokes => &mut self.strokes,
            Rail::Order | Rail::Stack => &mut self.order,
        }
    }

    /// The paint chosen in `rail` for `object`, a path object of `document`: its active row's,
    /// or its top paint of the rail's kind while none is, as the rail shows it.
    pub(crate) fn chosen(&self, rail: Rail, document: &Document, object: NodeId) -> Option<NodeId> {
        let state = match rail {
            Rail::Fills => &self.fills,
            Rail::Strokes => &self.strokes,
            Rail::Order | Rail::Stack => &self.order,
        };
        let listed = |paint: &NodeId| rail.lists(document, *paint);
        let held = |paint: &NodeId| ops::paints(document, object).any(|held| held == *paint);
        (state.active().map(NodeId))
            .filter(|paint| listed(paint) && held(paint))
            .or_else(|| ops::paints(document, object).rev().find(listed))
    }
}

/// What a rail draws with besides its editor's edits: its style, its rows, kept from frame to
/// frame for their allocation, the window's previews, which its vignettes are, and the window,
/// which its menu opens inside.
pub(crate) struct Drawn<'a> {
    /// Its style.
    pub(crate) style: Style,
    /// Its rows.
    pub(crate) items: &'a mut Vec<ListItem<'static>>,
    /// The window's previews.
    pub(crate) previews: &'a mut Previews,
    /// The window.
    pub(crate) window: Rect,
}

/// Draws the eyes at the rows' ends and keeps the one clicked; lets every row drag before or
/// after another while no gesture runs; asks for the rows' vignettes.
struct Eyes<'a> {
    document: &'a Document,
    id: WidgetId,
    style: Style,
    is_idle: bool,
    clicked: Option<NodeId>,
    previews: &'a mut Previews,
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

    fn preview(&mut self, item: &ListItem<'_>, extent: Extent) -> Option<ItemPreview> {
        self.previews.show(NodeId(item.id), extent)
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
        let response = ui.wait_while(!self.is_idle, |ui| ui.interact(id, slot));
        let clicked = response.pressed;
        // Drawn as the click leaves it: the change applies after the frame.
        let shown = node.is_muted() == clicked;
        let icon = if shown {
            koebi_icons::actions::EYE
        } else {
            koebi_icons::actions::EYE_CLOSED
        };
        let color = match (shown, response.hovered) {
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

/// The row of `paint`, a paint of `document`, labeled by its kind: the vignette of what it
/// paints, its kind's icon as the Outliner's rows show it until then; struck through and
/// dimmed when it is muted. `None` for a node that is no paint.
pub(crate) fn row(document: &Document, paint: NodeId) -> Option<ListItem<'static>> {
    let (label, icon) = Paint::of(document, paint)?.look();
    let label = tr(label);
    let muted = document.graph().node(paint)?.is_muted();
    let item = ListItem::new(paint.0, label).with_preview(icon);
    Some(item.with_dimmed(muted).with_struck(muted))
}

/// The content of the panel of `rail` in `rect` for the path objects `targets`, editing them
/// through `editing`: the lead's rows, top first, on whole pixels; to their right, a gap away,
/// the column of the buttons that add and remove one (none beside Paint Order), each a control
/// high and a gap below the other. Returns its height.
pub(crate) fn rail(
    ui: &mut Ui<'_>,
    (id, rect): (WidgetId, Rect),
    editing: &mut Editing<'_>,
    drawn: Drawn<'_>,
    (rails, rail, targets): (&mut Rails, Rail, PaintTargets<'_>),
) -> f32 {
    let object = targets.lead;
    let Drawn {
        style,
        items,
        previews,
        window,
    } = drawn;
    let area = inset(ui, rect);
    let button = ui.whole_pixels(ui.styles().button.height);
    let row_height = ui.whole_pixels(style.row_height);
    let has_buttons = rail.has_buttons();
    // The column of buttons and the gap before it, on whole pixels.
    let (side, gap, buttons_gap) = if has_buttons {
        let gap = ui.whole_pixels(style.gap);
        (button, gap, ui.whole_pixels(style.buttons_gap))
    } else {
        (0.0, 0.0, 0.0)
    };
    let column_height = side * 2.0 + buttons_gap;
    // The buttons first, at the top of the column beside the rail: the rows show what they did.
    if has_buttons {
        let column = Rect::from_min_max(
            Vec2::new(area.max.x - side, area.min.y),
            Vec2::new(area.max.x, area.min.y + column_height),
        );
        buttons::buttons(
            ui,
            (id, column, buttons_gap, window),
            editing,
            rails,
            (rail, targets),
        );
    }
    let state = rails.state(rail);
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
    // As high as the buttons beside it at least, or as its line saying it lists nothing.
    #[allow(clippy::cast_precision_loss, reason = "a few rows")]
    let listed = row_height * items.len() as f32;
    let least = if has_buttons { column_height } else { button };
    let mut rows = PropertyGroup::new(ui, area);
    let block = rows.wide_block(listed.max(least));
    let list = Rect::from_min_max(block.min, Vec2::new(block.max.x - side - gap, block.max.y));
    let mut eyes = Eyes {
        document,
        id: id.with(ids::LIST).with(ids::EYES),
        style,
        is_idle,
        clicked: None,
        previews,
    };
    let mut dropped = None;
    if items.is_empty() {
        let styles = ui.styles();
        let (font, color) = (styles.text.label.clone(), styles.text.secondary);
        let line = Rect::from_min_max(list.min, Vec2::new(list.max.x, list.min.y + button));
        ui.label(tr(rail.empty()), line, &font, color, Align::Start);
    } else {
        let options = ListOptions {
            selection: ListSelection::Single,
            drag: is_idle,
            secondary_selects: false,
            row_height: Some(row_height),
            ..ListOptions::LIST
        };
        // The row chosen is the rail's own: only the eyes and the drags wait.
        let list_id = id.with(ids::LIST);
        dropped = ui
            .live(|ui| ui.list(list_id, list, state, items, &options, &mut eyes))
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
            let place = place_in(document, object, paint)?;
            ops::mute_paints_at(document, &targets, place, !muted)
        });
    }
    if let (Some(place), Some(&moved)) = (dropped, state.dragged().first()) {
        let step = n_!("Move Paint");
        if rail.is_every_paint() {
            let order = moved_to(editing.session.document(), object, items, (moved, place));
            Edits::once(editing.session, step, |document| {
                ops::order_paints(document, object, &order)
            });
        } else if let Some(row) = dropped_row(items, (moved, place)) {
            Edits::once(editing.session, step, |document| {
                let from = place_in(document, object, NodeId(moved))?;
                ops::move_paints_at(document, &targets, from, row)
            });
        }
    }
    rows.height()
}

/// The top place of `paint` in `object`.
///
/// # Errors
///
/// When it does not paint it ([`OpError::WrongKind`]).
fn place_in(document: &Document, object: NodeId, paint: NodeId) -> Result<PaintPlace, OpError> {
    ops::place_of(document, object, paint).ok_or(OpError::WrongKind(paint))
}

/// The row the row of key `moved` among `items` (top first) takes once dropped at `place`,
/// counted among the rows without it; `None` when `place` names no row of the rail.
fn dropped_row(items: &[ListItem<'_>], (moved, place): (u64, DropPlace)) -> Option<usize> {
    let mut others = (items.iter().map(|item| item.id)).filter(|&key| key != moved);
    match place {
        DropPlace::Before(row) => others.position(|key| key == row),
        DropPlace::After(row) => others.position(|key| key == row).map(|at| at + 1),
        DropPlace::Into(_) | DropPlace::OnPreview(_) => None,
    }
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
pub(crate) fn moved_to(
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
