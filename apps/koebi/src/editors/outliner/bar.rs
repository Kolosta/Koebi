//! The Outliner's top bar, after the editor type: the search field, filling the bar up to
//! `outliner.search.width.max`, and the filter at its right end.
//!
//! - **The search** lists what holds the text typed, and what that lies under
//!   ([`super::filter`]), as the user types.
//! - **The filter** opens a popup, its button pressed while it leaves something out: the kinds
//!   of rows kept (objects, groups, pages, collections, each a toggle), the state of the objects
//!   kept (one of five), and *Invert*, which keeps the objects out of that state instead.
//!
//! What the bar changes is the Outliner's own: no undo step.

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_i18n::{n_, tr, trc};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{Align, BarLayout, Button, MenuState, Placement, TextField, Ui, WidgetId};

use super::View;
use super::filter::{Filter, Kinds, State};

/// The kinds of rows the filter keeps or leaves out, with their names and icons.
const KINDS: [(Kinds, &str, IconId); 4] = [
    (
        Kinds::OBJECTS,
        n_!("Objects"),
        koebi_icons::objects::BEZIER_CURVE,
    ),
    (
        Kinds::GROUPS,
        n_!("Groups"),
        koebi_icons::objects::SHAPE_CATEGORY,
    ),
    (
        Kinds::PAGES,
        n_!("Pages"),
        koebi_icons::objects::FRAME_FILLED,
    ),
    (
        Kinds::COLLECTIONS,
        n_!("Collections"),
        koebi_icons::objects::FOLDER,
    ),
];

/// What the top bar keeps between frames: the filter's popup.
#[derive(Clone, Debug)]
pub(super) struct Bar {
    filter: MenuState,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            filter: MenuState::new(),
        }
    }
}

/// Draws the top bar of the Outliner of `view` in `bar`, its popup inside `window`.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    design: &DesignSystem,
    window: Rect,
) {
    // The bar's parts, apart from the list's under the same editor id.
    let id = id.with(u64::from_le_bytes(*b"top-bar\0"));
    let side = bar.rect().height();
    let filter = bar.right(side);
    let widest = design.get(component::OUTLINER_SEARCH_WIDTH_MAX);
    let search = bar.left(bar.remaining().width().min(widest));
    TextField::new(id.with(1), &mut view.search)
        .icon(koebi_icons::interface::SEARCH)
        .placeholder(tr("Search"))
        .show(ui, search);
    filter_button(ui, id.with(2), view, filter, window);
}

/// The filter's button at `rect`, pressed while the filter leaves something out, and its
/// popup.
fn filter_button(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, rect: Rect, window: Rect) {
    Button::new(id)
        .icon(koebi_icons::actions::FILTER)
        .selected(view.filter.filters())
        .menu(&mut view.bar.filter, Placement::BELOW)
        .show(ui, rect);
    ui.tooltip(id, tr("Filter"), rect);
    if !view.bar.filter.is_open() {
        return;
    }
    let (row, gap) = (
        ui.styles().button.height,
        ui.styles().property_group.row_gap,
    );
    // Two titles, the kinds, the states and Invert.
    let rows = (2 + KINDS.len() + State::ALL.len() + 1) as f32;
    let size = Vec2::new(popup_width(ui), rows * row + (rows - 1.0) * gap);
    let filter = &mut view.filter;
    ui.popup(
        id.with(1),
        &mut view.bar.filter,
        size,
        window,
        |ui, inside| {
            settings(ui, id, inside, (row, gap), filter);
        },
    );
}

/// How wide the popup is: as its widest button asks.
fn popup_width(ui: &mut Ui<'_>) -> f32 {
    let kinds = KINDS.iter().map(|&(_, label, icon)| (label, Some(icon)));
    let states = State::ALL
        .iter()
        .map(|state| (trc(State::CONTEXT, state.label()), None));
    let kinds = kinds.map(|(label, icon)| (tr(label), icon));
    let invert = [(tr("Invert"), Some(koebi_icons::actions::SWAP_HORIZONTAL))];
    kinds
        .chain(states)
        .chain(invert)
        .map(|(label, icon)| {
            let button = Button::new(WidgetId::new("filter")).label(label);
            match icon {
                Some(icon) => button.leading_icon(icon),
                None => button,
            }
            .size(ui)
            .x
        })
        .fold(0.0, f32::max)
}

/// The filter's settings, in `inside`, rows `row` high and `gap` apart.
fn settings(
    ui: &mut Ui<'_>,
    id: WidgetId,
    inside: Rect,
    (row, gap): (f32, f32),
    filter: &mut Filter,
) {
    let mut y = inside.min.y;
    let mut next = || {
        let line = Rect::from_min_max(Vec2::new(inside.min.x, y), Vec2::new(inside.max.x, y + row));
        y += row + gap;
        line
    };
    let title = |ui: &mut Ui<'_>, text: &str, at: Rect| {
        let (font, color) = (
            ui.styles().text.detail.clone(),
            ui.styles().menu.title_color,
        );
        ui.label(text, at, &font, color, Align::Start);
    };
    title(ui, tr("Filter"), next());
    for (index, &(kind, label, icon)) in KINDS.iter().enumerate() {
        let kept = filter.kinds.contains(kind);
        let clicked = Button::new(id.with(10 + index as u64))
            .leading_icon(icon)
            .label(tr(label))
            .align(Align::Start)
            .selected(kept)
            .show(ui, next())
            .clicked;
        if clicked {
            filter.kinds = filter.kinds.with(kind, !kept);
        }
    }
    title(ui, tr("Object State"), next());
    for (index, &state) in State::ALL.iter().enumerate() {
        let clicked = Button::new(id.with(20 + index as u64))
            .label(trc(State::CONTEXT, state.label()))
            .align(Align::Start)
            .selected(filter.state == state)
            .show(ui, next())
            .clicked;
        if clicked {
            filter.state = state;
        }
    }
    // *Invert* means nothing while every state is kept.
    let clicked = Button::new(id.with(30))
        .leading_icon(koebi_icons::actions::SWAP_HORIZONTAL)
        .label(tr("Invert"))
        .align(Align::Start)
        .selected(filter.invert && filter.state != State::All)
        .enabled(filter.state != State::All)
        .show(ui, next())
        .clicked;
    if clicked {
        filter.invert = !filter.invert;
    }
}
