//! The Outliner's top bar, after the editor type: the mode, the search field, filling the bar
//! up to `outliner.search.width.max`, then the sync with a viewport and the filter at its right
//! end.
//!
//! - **The mode** ([`super::mode`]), a dropdown showing its icon: Collections or Layers. Each
//!   mode keeps its own folds and scroll position.
//! - **The search** lists what holds the text typed, and what that lies under
//!   ([`super::filter`]), as the user types.
//! - **The sync** waits for the viewport to sync with, then lists only the pages it shows
//!   ([`super::sync`]); its button is pressed while it waits or syncs, and ends either. Without
//!   a viewport in the window, it is off and nothing waits.
//! - **The filter** opens a popup, its button pressed while it leaves something out: the kinds
//!   of rows kept (objects, groups, pages, collections, each a toggle; collections not in
//!   Layers mode), the state of the objects kept (one of five), and *Invert*, which keeps the
//!   objects out of that state instead.
//!
//! What the bar changes is the Outliner's own: no undo step.

use core::time::Duration;

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_i18n::{n_, tr, trc};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    Align, BarLayout, Button, Dropdown, MenuItem, MenuState, Placement, TextField, Ui, WidgetId,
};

use super::View;
use super::filter::{Filter, Kinds, State};
use super::mode::Mode;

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

/// The search field, under the bar's id ([`id`]).
pub(super) const SEARCH_FIELD: u64 = 1;
/// The sync's button, under the bar's id.
pub(super) const SYNC_BUTTON: u64 = 2;
/// The filter's button, under the bar's id.
pub(super) const FILTER_BUTTON: u64 = 3;
/// The filter's popup, under the filter's button.
pub(super) const POPUP: u64 = 1;
/// The first kind's toggle, under the filter's button; the others follow in [`KINDS`]'s order.
pub(super) const KIND: u64 = 10;
/// The first state's button, under the filter's button; the others follow in
/// [`State::ALL`]'s order.
pub(super) const STATE: u64 = 20;
/// The *Invert* toggle, under the filter's button.
pub(super) const INVERT: u64 = 30;
/// The mode's dropdown, under the bar's id.
pub(super) const MODE_BUTTON: u64 = 4;

/// The id of the top bar of the Outliner of id `editor`, apart from the list's parts.
pub(super) fn id(editor: WidgetId) -> WidgetId {
    editor.with(u64::from_le_bytes(*b"top-bar\0"))
}

/// What the top bar keeps between frames: the mode's menu and the filter's popup.
#[derive(Clone, Debug)]
pub(super) struct Bar {
    mode: MenuState,
    filter: MenuState,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            mode: MenuState::new(),
            filter: MenuState::new(),
        }
    }
}

/// Draws the top bar of the Outliner of `view` in `bar`, its popup inside `window`;
/// `viewports` says whether the window shows a viewport to sync with.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    design: &DesignSystem,
    (window, viewports): (Rect, bool),
) {
    let id = self::id(id);
    // The wait ends before the button shows it.
    if !viewports {
        view.stop_waiting();
    }
    super::sync::wait(ui, id, window, view);
    let side = bar.rect().height();
    mode_dropdown(ui, id.with(MODE_BUTTON), view, bar, window);
    let filter = bar.right(side);
    let sync = bar.right(side);
    let widest = design.get(component::OUTLINER_SEARCH_WIDTH_MAX);
    let search = bar.left(bar.remaining().width().min(widest));
    TextField::new(id.with(SEARCH_FIELD), &mut view.search)
        .icon(koebi_icons::interface::SEARCH)
        .placeholder(tr("Search"))
        .show(ui, search);
    sync_button(ui, id.with(SYNC_BUTTON), view, sync, viewports);
    filter_button(ui, id.with(FILTER_BUTTON), view, filter, window);
}

/// The mode's dropdown, from the left of `bar`, its menu inside `window`.
fn mode_dropdown(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    window: Rect,
) {
    let current = view.mode;
    let items = Mode::ALL.map(|mode| {
        MenuItem::action(tr(mode.label()))
            .icon(mode.icon())
            .tooltip(tr(mode.tooltip()))
            .selected(mode == current)
    });
    let dropdown = Dropdown::new(id, &mut view.bar.mode, &items).icon(current.icon());
    let rect = bar.left(dropdown.size(ui).x);
    if let Some(choice) = dropdown.show(ui, rect, window)
        && let Some(&mode) = Mode::ALL.get(choice.index())
        && mode != current
    {
        view.mode = mode;
        // The dropdown was drawn before the change: the next frame shows it settled.
        ui.request_redraw_after(Duration::ZERO);
    }
    ui.tooltip(id, tr("Display Mode"), rect);
}

/// The sync's button at `rect`, pressed while the Outliner waits for a viewport or is synced
/// with one: it ends either, or starts the wait, when the window shows `viewports`.
fn sync_button(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, rect: Rect, viewports: bool) {
    let was = view.synced().is_some() || view.waits();
    let mut on = was;
    Button::new(id)
        .icon(koebi_icons::editors::VIEWPORT)
        .toggle(&mut on)
        .enabled(viewports || was)
        .show(ui, rect);
    if on != was {
        view.toggle_sync();
    }
    // While the Outliner waits, the wait covers the button: no tooltip shows.
    let tip = if !viewports && !was {
        tr("No viewport to sync with in this window")
    } else if view.synced().is_some() {
        tr("Stop syncing with the viewport")
    } else {
        tr("Sync with a viewport")
    };
    ui.tooltip(id, tip, rect);
}

/// The filter's button at `rect`, pressed while the filter leaves something out, and its
/// popup.
fn filter_button(ui: &mut Ui<'_>, id: WidgetId, view: &mut View, rect: Rect, window: Rect) {
    Button::new(id)
        .icon(koebi_icons::actions::FILTER)
        .selected(view.filter.filters(view.layout()))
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
    // Collections mean nothing in Layers mode: the last kind is left out.
    let kinds = match view.mode {
        Mode::Collections => &KINDS[..],
        Mode::Layers => &KINDS[..KINDS.len() - 1],
    };
    // Two titles, the kinds, the states and Invert.
    let rows = (2 + kinds.len() + State::ALL.len() + 1) as f32;
    let size = Vec2::new(popup_width(ui), rows * row + (rows - 1.0) * gap);
    let filter = &mut view.filter;
    let before = *filter;
    ui.popup(
        id.with(POPUP),
        &mut view.bar.filter,
        size,
        window,
        |ui, inside| {
            settings(ui, id, inside, (row, gap, kinds), filter);
        },
    );
    if *filter != before {
        // The filter's button, and a state's button above the one chosen, were drawn before
        // the change: the next frame shows it settled.
        ui.request_redraw_after(Duration::ZERO);
    }
}

/// How wide the popup is: as its widest title or button asks.
fn popup_width(ui: &mut Ui<'_>) -> f32 {
    let font = ui.styles().text.detail.clone();
    let titles = [tr("Filter"), tr("Object State")].map(|title| ui.text_width(title, &font));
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
        .chain(titles)
        .fold(0.0, f32::max)
}

/// The filter's settings, in `inside`, rows `row` high and `gap` apart, with the toggles of
/// `kinds`.
fn settings(
    ui: &mut Ui<'_>,
    id: WidgetId,
    inside: Rect,
    (row, gap, kinds): (f32, f32, &[(Kinds, &str, IconId)]),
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
    for (index, &(kind, label, icon)) in kinds.iter().enumerate() {
        let mut kept = filter.kinds.contains(kind);
        Button::new(id.with(KIND + index as u64))
            .leading_icon(icon)
            .label(tr(label))
            .align(Align::Start)
            .toggle(&mut kept)
            .show(ui, next());
        filter.kinds = filter.kinds.with(kind, kept);
    }
    title(ui, tr("Object State"), next());
    // One state at a time: the chosen one stays chosen when pressed again, another one shows
    // chosen from the frame of the click on.
    for (index, &state) in State::ALL.iter().enumerate() {
        let button = Button::new(id.with(STATE + index as u64))
            .label(trc(State::CONTEXT, state.label()))
            .align(Align::Start);
        if filter.state == state {
            button.selected(true).show(ui, next());
        } else {
            let mut chosen = false;
            button.toggle(&mut chosen).show(ui, next());
            if chosen {
                filter.state = state;
            }
        }
    }
    // *Invert* means nothing while every state is kept.
    let applies = filter.state != State::All;
    let mut invert = filter.invert && applies;
    Button::new(id.with(INVERT))
        .leading_icon(koebi_icons::actions::SWAP_HORIZONTAL)
        .label(tr("Invert"))
        .align(Align::Start)
        .toggle(&mut invert)
        .enabled(applies)
        .show(ui, next());
    if applies {
        filter.invert = invert;
    }
}
