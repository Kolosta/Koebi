//! Menus that search ([`Ui::search_menu`]): a text field heads the root menu, typed into as soon
//! as it opens, and the caller lists only the items its text finds ([`MenuState::finds`]).
//!
//! - **Opening** highlights the item marked selected, or the first that can be chosen.
//! - **Typing** filters the items the caller gives, from the next frame on: the first item that
//!   can be chosen takes the highlight, the list scrolls back to its top, and submenus close.
//!   The root keeps the size it opened with, so that it does not jump while it shrinks.
//! - **Keys**: Up and Down move the highlight of the innermost menu open while the text edits;
//!   Enter chooses the highlighted item, or opens the submenu it leads to; Escape closes that
//!   submenu, or the menu from its root. Left and Right move the caret, and Space types a
//!   space: they choose nothing.
//! - **Closing**: as other menus, but the pointer wandering away while the text edits closes
//!   nothing; a press outside the menu or Escape does.
//! - **Nothing found**: the root shows a dimmed row saying so.
//! - **Matching** folds the case of letters, and allocates nothing: the text is folded once,
//!   when it changes.

use koebi_core::{Rect, Vec2};

use super::{MenuAction, MenuItem, MenuState};
use crate::id::WidgetId;
use crate::ui::Ui;
use crate::widgets::text_field::{SelectOnFocus, TEXT_CONFIRM, TextField};

/// The widget key of the search field, under the menu's id.
const FIELD: u64 = (1 << 41) + 1;

/// What a searching menu keeps: its text and the text folded, whether the field edits since the
/// menu opened and the size its root opened with. The buffers stay from one opening to the
/// next.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Search {
    /// The text typed.
    pub(super) text: String,
    /// The text, its letters' case folded.
    folded: String,
    /// The field was asked to edit since the menu opened.
    started: bool,
    /// The text changed in the last frame: the items the caller gives now are found by it.
    pub(super) changed: bool,
    /// The size of the root since it opened, in the window's logical pixels: it only grows.
    pub(super) opened: Vec2,
}

impl Search {
    /// A search of nothing, allocating nothing.
    pub(super) const fn new() -> Self {
        Self {
            text: String::new(),
            folded: String::new(),
            started: false,
            changed: false,
            opened: Vec2::ZERO,
        }
    }

    /// Forgets the text, keeping the buffers.
    pub(super) fn clear(&mut self) {
        self.text.clear();
        self.folded.clear();
        self.started = false;
        self.changed = false;
        self.opened = Vec2::ZERO;
    }

    /// Folds the text again after it changed.
    fn refold(&mut self) {
        self.folded.clear();
        self.folded
            .extend(self.text.chars().flat_map(char::to_lowercase));
    }

    /// `true` when `label` holds the text, letters compared without their case; always for an
    /// empty text.
    pub(super) fn finds(&self, label: &str) -> bool {
        if self.folded.is_empty() {
            return true;
        }
        let mut rest = label.chars().flat_map(char::to_lowercase);
        loop {
            let mut from = rest.clone();
            if self
                .folded
                .chars()
                .all(|wanted| from.next() == Some(wanted))
            {
                return true;
            }
            if rest.next().is_none() {
                return false;
            }
        }
    }
}

impl MenuState {
    /// The text typed into the menu's search field ([`Ui::search_menu`]); empty for a menu that
    /// does not search.
    pub fn search(&self) -> &str {
        &self.search.text
    }

    /// `true` when `label` holds the text typed into the search field, letters compared
    /// without their case: what the caller lists. Always for an empty text.
    pub fn finds(&self, label: &str) -> bool {
        self.search.finds(label)
    }

    /// Before the frame's keys, when the menu opens or its text changed in the last frame (the
    /// items the caller gives now are those it found): the item marked selected on opening, the
    /// first that can be chosen otherwise, takes the highlight, the root scrolls back to its top
    /// and the submenus close. The pointer takes the highlight back only by moving.
    pub(super) fn search_found(&mut self, items: &[MenuItem<'_>]) {
        let is_opening = !self.search.started;
        if !core::mem::take(&mut self.search.changed) && !is_opening {
            return;
        }
        self.close_below(0);
        let selected = is_opening
            .then(|| {
                (items.iter()).position(|item| {
                    matches!(item, MenuItem::Action(MenuAction { selected: true, .. }))
                        && item.is_active_at(0)
                })
            })
            .flatten();
        self.levels[0].highlighted = selected.or_else(|| first_active(items));
        self.levels[0].scroll = 0.0;
        // Another item may lie under the pointer now.
        self.pointed = None;
        self.rest = None;
    }
}

/// What the search field did in a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Typed {
    /// Enter: the highlighted item is chosen, or the submenu it leads to opens.
    pub(super) entered: bool,
    /// Escape: the innermost submenu closes, or the menu from its root.
    pub(super) cancelled: bool,
}

/// The search field of menu `id`, editing `text`.
fn field(id: WidgetId, text: &mut String) -> TextField<'_> {
    TextField::new(id.with(FIELD), text)
        .icon(koebi_icons::interface::SEARCH)
        .select_on_focus(SelectOnFocus::End)
}

/// The first item of `items` the root can highlight.
fn first_active(items: &[MenuItem<'_>]) -> Option<usize> {
    items.iter().position(|item| item.is_active_at(0))
}

impl Ui<'_> {
    /// What the search field of menu `id` heads its root with: the narrowest the root is, room
    /// for the field beside the items' margins, and the band's height, the field and the menu's
    /// padding above it.
    pub(super) fn search_head(&mut self, id: WidgetId) -> Vec2 {
        let mut nothing = String::new();
        let field = field(id, &mut nothing).size(self);
        let style = &self.styles().menu;
        Vec2::new(
            field.x + 2.0 * (style.item_margin + style.border_width),
            style.padding_vertical + field.y,
        )
    }

    /// The search field of the root menu, in `panel` (its content, inside the border) under
    /// `id`: edits from the menu's first frame, and again after a press elsewhere in the menu
    /// ended its edit.
    pub(super) fn search_field(
        &mut self,
        id: WidgetId,
        state: &mut MenuState,
        panel: Rect,
        placeholder: &str,
    ) -> Typed {
        let head = self.search_head(id);
        let style = &self.styles().menu;
        let (margin, top) = (style.item_margin, style.padding_vertical);
        let rect = Rect::from_min_max(
            Vec2::new(panel.min.x + margin, panel.min.y + top),
            Vec2::new(panel.max.x - margin, panel.min.y + head.y),
        );
        if !state.search.started {
            state.search.started = true;
            self.edit_text_field(id.with(FIELD));
        }
        // Read before the field uses it: a press outside the field ends its edit too.
        let entered = self.triggered(&TEXT_CONFIRM);
        let response = field(id, &mut state.search.text)
            .placeholder(placeholder)
            .show(self, rect);
        if response.changed {
            state.search.refold();
            state.search.changed = true;
            // The caller lists what the text finds in the next frame.
            self.request_redraw_after(core::time::Duration::ZERO);
        }
        let typed = Typed {
            entered: entered && response.confirmed(),
            cancelled: response.cancelled(),
        };
        if response.ended.is_some() && !typed.entered && !typed.cancelled {
            // Typing goes on: a press elsewhere in the menu only took the field's edit away.
            self.edit_text_field(id.with(FIELD));
        }
        typed
    }

    /// Edits the search field of the menu `id` again: Enter found nothing to choose.
    pub(super) fn search_again(&mut self, id: WidgetId) {
        self.edit_text_field(id.with(FIELD));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searching(text: &str) -> Search {
        let mut search = Search::new();
        search.text.push_str(text);
        search.refold();
        search
    }

    #[test]
    fn a_search_finds_what_holds_its_text_whatever_the_case() {
        let search = searching("ci");
        assert!(search.finds("Circle"));
        assert!(search.finds("Big Circle"));
        assert!(search.finds("DECIMAL"));
        assert!(!search.finds("Rectangle"));
        assert!(!search.finds("c"));
        assert!(searching("").finds("anything"));
        // Folding reaches beyond ASCII.
        assert!(searching("étoile").finds("Grande ÉTOILE"));
        assert!(searching("円").finds("赤い円"));
    }

    #[test]
    fn clearing_a_search_keeps_its_buffers() {
        let mut search = searching("a longer search text");
        let capacity = (search.text.capacity(), search.folded.capacity());
        search.clear();
        assert!(search.text.is_empty() && search.finds("anything"));
        assert_eq!((search.text.capacity(), search.folded.capacity()), capacity);
    }
}
