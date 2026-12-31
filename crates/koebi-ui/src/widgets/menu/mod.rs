//! Menus: floating panels of items, opened at the pointer (context menus) or beside a control
//! (dropdowns, menu buttons), drawn above everything, with submenus.
//!
//! - **Items** ([`MenuItem`], [`item`]): actions with an icon, a label, a shortcut hint, a
//!   checkbox, disabled or marked as the current choice; submenus, eight levels deep
//!   at most; separators and titles.
//! - **Opening** ([`MenuState`]): at a point, or beside a control with a
//!   [`Placement`](crate::Placement) that
//!   flips when the window has no room; a menu opening below or above its control is at least
//!   as wide, and where the two meet, the menu squares its corners ([`layout`]).
//! - **Submenus** open beside their item, a gap away from their menu, at a press or when the
//!   pointer rests on it (`semantic.input.submenu.delay`; the shorter
//!   `semantic.input.submenu.switch-delay` once one is open), cascading the way the previous
//!   level went. While the pointer moves from the item towards the open submenu, the items it
//!   crosses wait (`semantic.input.submenu.grace` at most) ([`interact`]).
//! - **Options**: one set or not shows the box of a checkbox ([`MenuItem::checked`]), the
//!   current one of several the selected colors ([`MenuItem::radio`]). Choosing one, with the
//!   pointer or the keyboard, reports it and leaves the menu open.
//! - **Closing**: choosing another item closes every menu, and so do a press outside them (which
//!   nothing else receives) and the pointer moving farther than
//!   `semantic.input.menu.close-distance` from the menus and their control. Leaving a menu
//!   closes nothing by itself.
//! - **Keyboard**, wherever the pointer is: [`MENU_NEXT`], [`MENU_PREVIOUS`],
//!   [`MENU_OPEN_SUBMENU`], [`MENU_CLOSE_SUBMENU`], [`MENU_CHOOSE`] and [`MENU_CLOSE`] (which
//!   closes the innermost menu). The pointer takes the highlight back only when it moves.
//! - **Long menus** scroll with the wheel and follow the keyboard's highlight.
//! - **Searching** ([`Ui::search_menu`], [`search`]): a text field heads the root menu, typed
//!   into at once, and the caller lists the items its text finds ([`MenuState::finds`]). The
//!   arrows left and right move the field's caret: Enter opens a submenu.
//! - **Custom content**: [`Ui::popup`] opens and closes like a menu and draws what the caller
//!   gives it ([`popup`]).

mod interact;
mod item;
mod layout;
mod popup;
mod search;
mod state;
mod style;

#[cfg(test)]
mod tests;

pub use item::{MenuAction, MenuItem, MenuItems, MenuMark, Submenu};
pub use state::{MenuChoice, MenuState};
pub use style::MenuStyle;

use koebi_core::input::Key;
use koebi_core::{Rect, Vec2};
use koebi_i18n::tr;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::{Corners, RectPrimitive};

use self::layout::RowLook;
use self::state::MAX_DEPTH;
use crate::id::WidgetId;
use crate::routing::Layer;
use crate::ui::Ui;
use crate::widgets::parts::Side;
use crate::widgets::repeating;

/// An open menu: its keys apply wherever the pointer is.
pub const MENU: Context = Context::new("menu");

/// Closes the innermost open menu without choosing.
pub static MENU_CLOSE: ActionDef = ActionDef {
    id: "menu.close",
    label: "Close menu",
    description: "Closes the innermost open menu without choosing anything.",
    context: MENU,
    defaults: &[Shortcut::key(Key::Escape)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// Highlights the next item.
pub static MENU_NEXT: ActionDef = ActionDef {
    id: "menu.next",
    label: "Next item",
    description: "Highlights the next item of the innermost open menu.",
    context: MENU,
    defaults: &[repeating(Key::Down)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 6)),
};

/// Highlights the previous item.
pub static MENU_PREVIOUS: ActionDef = ActionDef {
    id: "menu.previous",
    label: "Previous item",
    description: "Highlights the previous item of the innermost open menu.",
    context: MENU,
    defaults: &[repeating(Key::Up)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 5)),
};

/// Opens the submenu of the highlighted item.
pub static MENU_OPEN_SUBMENU: ActionDef = ActionDef {
    id: "menu.open-submenu",
    label: "Open submenu",
    description: "Opens the submenu of the highlighted item and highlights its first item.",
    context: MENU,
    defaults: &[Shortcut::key(Key::Right)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Fold, 4)),
};

/// Closes the innermost submenu.
pub static MENU_CLOSE_SUBMENU: ActionDef = ActionDef {
    id: "menu.close-submenu",
    label: "Close submenu",
    description: "Closes the innermost submenu and goes back to its item.",
    context: MENU,
    defaults: &[Shortcut::key(Key::Left)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Fold, 3)),
};

/// Chooses the highlighted item, or opens its submenu.
pub static MENU_CHOOSE: ActionDef = ActionDef {
    id: "menu.choose",
    label: "Choose item",
    description: "Chooses the highlighted item of the open menu, or opens its submenu.",
    context: MENU,
    defaults: &[
        Shortcut::key(Key::Enter),
        Shortcut::key(Key::KeypadEnter),
        Shortcut::key(Key::Space),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// The actions of menus, for the keymap.
pub static MENU_ACTIONS: ActionGroup = ActionGroup {
    name: "Menus",
    actions: &[
        &MENU_CLOSE,
        &MENU_NEXT,
        &MENU_PREVIOUS,
        &MENU_OPEN_SUBMENU,
        &MENU_CLOSE_SUBMENU,
        &MENU_CHOOSE,
    ],
};

/// The widget key of the region behind the menus that catches presses outside them.
const OUTSIDE: u64 = u64::MAX;

/// The widget key of the panel of `level`.
fn panel_key(level: usize) -> u64 {
    (1 << 40) + level as u64
}

/// The widget key of `item` of `level`.
fn item_key(level: usize, item: usize) -> u64 {
    ((level as u64 + 1) << 32) | item as u64
}

/// The panel of `size` at `origin`, moved as little as it takes to stay inside `bounds`.
fn around_pointer(origin: Vec2, size: Vec2, bounds: Rect) -> Rect {
    let keep = |start: f32, length: f32, low: f32, high: f32| start.min(high - length).max(low);
    Rect::from_origin_size(
        Vec2::new(
            keep(origin.x, size.x, bounds.min.x, bounds.max.x),
            keep(origin.y, size.y, bounds.min.y, bounds.max.y),
        ),
        size,
    )
}

/// The rectangle of a context menu of `size` opened at `point`: right and down from it when
/// there is room, else left or up, kept inside `bounds`.
fn at_point(point: Vec2, size: Vec2, bounds: Rect) -> Rect {
    let x = if point.x + size.x <= bounds.max.x {
        point.x
    } else {
        point.x - size.x
    };
    let y = if point.y + size.y <= bounds.max.y {
        point.y
    } else {
        point.y - size.y
    };
    let keep = |start: f32, length: f32, low: f32, high: f32| start.min(high - length).max(low);
    Rect::from_origin_size(
        Vec2::new(
            keep(x, size.x, bounds.min.x, bounds.max.x),
            keep(y, size.y, bounds.min.y, bounds.max.y),
        ),
        size,
    )
}

impl Ui<'_> {
    /// Shows the menu of `state` and its open submenus when it is open, above everything,
    /// kept inside `window` (the whole window, in its logical pixels), and returns the item chosen
    /// this frame.
    ///
    /// Shown from a zoomable space ([`Ui::space`]), the menu opens at the window's scale
    /// beside its anchor mapped to the window: it stays readable at any zoom.
    ///
    /// Submenus open beside their item when the pointer rests on it
    /// (`semantic.input.submenu.delay`, or the shorter `semantic.input.submenu.switch-delay` once
    /// one is open) or at a press; while the pointer moves towards an open submenu, the items it
    /// crosses wait (`semantic.input.submenu.grace` at most). A press on an
    /// item chooses it, and so does the release over it of the press that opened the menu, held
    /// down that far. Choosing closes every menu, unless the item is an option
    /// ([`MenuItem::checked`], [`MenuItem::radio`]): change it, the menu shows it changed and
    /// stays open. A press outside the menus (which nothing else receives) closes them, and so
    /// does the pointer moving farther than `semantic.input.menu.close-distance` from them;
    /// leaving a menu closes nothing by itself. The keyboard works wherever the pointer is
    /// ([`MENU_NEXT`], [`MENU_PREVIOUS`], [`MENU_OPEN_SUBMENU`], [`MENU_CLOSE_SUBMENU`],
    /// [`MENU_CHOOSE`], and [`MENU_CLOSE`] for the innermost menu); long menus scroll. Menus
    /// nest eight levels deep at most.
    pub fn menu(
        &mut self,
        id: WidgetId,
        state: &mut MenuState,
        items: &[MenuItem<'_>],
        window: Rect,
    ) -> Option<MenuChoice> {
        self.menu_shown(id, state, items, window, None)
    }

    /// Shows the menu of `state` as [`Ui::menu`] does, a search field showing `placeholder`
    /// heading its root: list in `items` only what [`MenuState::finds`]. The field edits from
    /// the first frame, the item marked selected (or the first) highlighted; Up and Down move
    /// the highlight of the innermost menu open, Enter chooses it or opens the submenu it
    /// leads to, Escape closes that submenu or the menu from its root, and the pointer moving
    /// away closes nothing. A choice made while the text finds a list of its own is not the
    /// one a menu opened at the pointer opens over next.
    pub fn search_menu(
        &mut self,
        id: WidgetId,
        state: &mut MenuState,
        items: &[MenuItem<'_>],
        window: Rect,
        placeholder: &str,
    ) -> Option<MenuChoice> {
        if items.is_empty() && state.is_open() {
            // Nothing found: a dimmed row says so.
            let nothing = [MenuItem::action(tr("Nothing found")).enabled(false)];
            return self.menu_shown(id, state, &nothing, window, Some(placeholder));
        }
        self.menu_shown(id, state, items, window, Some(placeholder))
    }

    /// The menu of `state`, headed by a search field showing `search` when it searches.
    fn menu_shown(
        &mut self,
        id: WidgetId,
        state: &mut MenuState,
        items: &[MenuItem<'_>],
        window: Rect,
        search: Option<&str>,
    ) -> Option<MenuChoice> {
        if !state.is_open() {
            return None;
        }
        // Placed at the window's scale, beside its anchor mapped to the window; a space that
        // cannot be drawn shows nothing, its menus neither.
        state.space = self.window_space();
        if !state.space.is_valid() {
            state.close();
            return None;
        }
        state.prune(items);
        if search.is_some() {
            state.search_found(items);
        }
        self.grab(MENU);
        let keys = self.menu_keys(state, items, search.is_some());
        // The option chosen, the menu staying open.
        let mut set = None;
        if let Some(choice) = keys.choice {
            if !state.stays_after(items, &choice) {
                state.close_with(&choice);
                return Some(choice);
            }
            set = Some(choice);
        }
        if !state.is_open() {
            return None;
        }
        if state.levels[0].rect.is_empty() && self.input().is_down() {
            // Its first frame: opened by a press still down.
            state.held = self.state.held_press();
        }
        // The pointer first, against the last frame: this frame shows what it decides.
        let hovered = self.menu_hovered(id, state, items);
        self.menu_pointer(state, items, hovered);
        let released = self.menu_released(state, hovered);
        let head = search.map(|_| self.search_head(id));
        let frames = self.menu_layout(state, items, window, (keys.moved, head));
        let depth = state.depth;
        let mut panels = [Rect::ZERO; MAX_DEPTH];
        for (panel, frame) in panels.iter_mut().zip(&frames).take(depth) {
            *panel = frame.rect();
        }
        // Typing, the pointer may lie anywhere.
        if search.is_none() && self.menu_too_far(state, &panels[..depth]) {
            state.close();
            // Its control, drawn earlier in this frame, shows open until the next one.
            self.request_redraw_at(self.input().time());
            return set;
        }

        let style = &self.styles().menu;
        let (mut chosen, mut opened, mut typed) = (None, None, search::Typed::default());
        self.on_layer(Layer::FLOATING, |ui| {
            // Presses outside the menus close them, and reach nothing else.
            let outside = ui.interact(id.with(OUTSIDE), window);
            if outside.pressed || outside.secondary_pressed {
                state.close();
                return;
            }
            // The gaps between the menus are no outside: a press there falls on nothing.
            for pair in panels[..depth].windows(2) {
                if let Some(gap) = layout::between(pair[0], pair[1]) {
                    ui.block(gap);
                }
            }
            for (level, frame) in frames.iter().enumerate().take(depth) {
                let Some(level_items) = state.items_at(items, level) else {
                    break;
                };
                let panel = frame.rect();
                let panel_id = id.with(panel_key(level));
                ui.identified_zone(panel, MENU, panel_id, |ui| {
                    if frame.overflow > 0.0 && ui.pointer_within(panel_id) {
                        let scroll = &mut state.levels[level].scroll;
                        *scroll = (*scroll - ui.input().wheel().y * style.wheel_step)
                            .clamp(0.0, frame.overflow);
                    }
                    let radii = match (level, frame.placed, state.control()) {
                        (0, Some(placed), Some(control)) => {
                            placed.panel_corners(control, Corners::all(style.corner_radius))
                        }
                        _ => Corners::all(style.corner_radius),
                    };
                    ui.scene().push_rect(
                        &RectPrimitive::new(panel, style.background)
                            .with_corner_radii(radii)
                            .with_border(style.border_width, style.border_color),
                    );
                    let content = panel.inset(style.border_width);
                    if let (0, Some(placeholder)) = (level, search) {
                        typed = ui.search_field(id, state, content, placeholder);
                    }
                    // The rows, below what heads them.
                    let top = (content.min.y + frame.head).min(content.max.y);
                    let content = Rect::from_min_max(Vec2::new(content.min.x, top), content.max);
                    let child = (level + 1 < depth).then(|| state.levels[level + 1].parent);
                    let child_left = frames
                        .get(level + 1)
                        .and_then(|frame| frame.placed)
                        .is_some_and(|placed| placed.side == Side::Left);
                    let scroll = state.levels[level].scroll;
                    let highlighted = state.levels[level].highlighted;
                    ui.clipped(content, |ui| {
                        for (index, item, row) in layout::rows(style, level_items, content, scroll)
                        {
                            if !matches!(item, MenuItem::Action(_) | MenuItem::Submenu(_)) {
                                continue;
                            }
                            let item_id = id.with(item_key(level, index));
                            let response = ui.interact(item_id, row);
                            if let MenuItem::Action(MenuAction {
                                tooltip: Some(tooltip),
                                ..
                            }) = item
                            {
                                ui.tooltip(item_id, tooltip, row);
                            }
                            let fired = response.pressed || released == Some((level, index));
                            // One choice a frame: the keyboard's came first.
                            if !fired || !item.is_active_at(level) || set.is_some() {
                                continue;
                            }
                            match item {
                                MenuItem::Submenu(_) => opened = Some((level, index)),
                                item if item.is_marked() => set = Some(state.choice(level, index)),
                                _ => chosen = Some(state.choice(level, index)),
                            }
                        }
                        // Then every row, as the option set leaves it: here, not in a submenu
                        // the pointer closed meanwhile.
                        let changed = set
                            .filter(|set| {
                                set.path().len() == level + 1
                                    && *set == state.choice(level, set.index())
                            })
                            .map(|set| set.index());
                        for (index, _, row) in layout::rows(style, level_items, content, scroll) {
                            let item = &layout::settled(level_items, index, changed);
                            let active = item.is_active_at(level);
                            let lit =
                                active && (highlighted == Some(index) || child == Some(index));
                            let selected = item.is_current();
                            let look = match (lit, selected) {
                                (true, true) => RowLook::SelectedHighlighted,
                                (true, false) => RowLook::Highlighted,
                                (false, true) => RowLook::Selected,
                                (false, false) => RowLook::Normal,
                            };
                            let toward_left = child == Some(index) && child_left;
                            layout::draw_row(
                                ui,
                                item,
                                row,
                                &frame.columns,
                                look,
                                active,
                                toward_left,
                            );
                        }
                    });
                });
                state.levels[level].rect = panel;
            }
        });
        if !state.is_open() {
            return set;
        }
        if typed.cancelled {
            // A submenu Enter opened closes alone, typing going on; the root closes the menu.
            if state.depth > 1 {
                state.close_below(state.depth - 2);
                self.search_again(id);
            } else {
                state.close();
            }
            return None;
        }
        if typed.entered && chosen.is_none() {
            // The innermost menu's highlight: a choice, or a submenu Enter opens, its first
            // item highlighted, typing going on.
            let deepest = state.depth - 1;
            let level_items = state.items_at(items, deepest).unwrap_or_default();
            let highlighted = state.levels[deepest].highlighted;
            match highlighted.and_then(|index| Some((index, level_items.get(index)?))) {
                Some((index, item @ MenuItem::Action(action))) if action.enabled => {
                    let choice = Some(state.choice(deepest, index));
                    if item.is_marked() {
                        set = choice;
                        self.search_again(id);
                    } else {
                        chosen = choice;
                    }
                }
                Some((index, item)) if item.opens(deepest).is_some() => {
                    let submenu = item.opens(deepest).unwrap_or_default();
                    if state.open_submenu(deepest, index) {
                        state.step(submenu, deepest + 1, true);
                    }
                    self.search_again(id);
                }
                _ => self.search_again(id),
            }
        }
        if let Some(choice) = chosen {
            state.close_with(&choice);
            return Some(choice);
        }
        if let Some((level, item)) = opened {
            // A press is an event: the frame after it, asked for, shows the submenu.
            state.open_submenu(level, item);
            state.aim_from(level, self.window_pointer());
            state.held = (self.input().is_down())
                .then(|| self.state.held_press())
                .flatten();
            state.rest = None;
            state.pointed = Some((level, item));
        }
        if let Some(choice) = &set {
            state.remember(choice);
            // What the option changes may be drawn already in this frame.
            self.request_redraw_at(self.input().time());
        }
        set
    }
}
