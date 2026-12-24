//! [`ListState`]: what a list keeps between frames, and the selection rules.

use std::collections::HashSet;

use core::time::Duration;

use koebi_core::Vec2;

use super::drag::Gap;
use super::layout::{Group, Preview, Row, subtree_end};
use super::{DropPlace, ListItem, ListSelection};
use crate::widgets::ScrollState;

/// An opening or closing fold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fold {
    pub(super) id: u64,
    /// Openness when the animation started, from 0 (folded) to 1 (unfolded).
    pub(super) from: f32,
    /// Openness now.
    pub(super) current: f32,
    /// When the animation started: the first frame that lays the list out after the change.
    pub(super) start: Option<Duration>,
}

/// A press on a row that may become a drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Drag {
    /// The row pressed: it holds the pointer until the release.
    pub(super) row: u64,
    /// Where the press happened.
    pub(super) origin: Vec2,
    /// Whether the row was selected: the drag carries the selection, or the row alone.
    pub(super) selection: bool,
    /// Past the threshold: rows are being dragged.
    pub(super) started: bool,
    /// Cancelled: the release moves nothing.
    pub(super) cancelled: bool,
    /// Where the rows would go, and its preview when it shows.
    pub(super) target: Option<(DropPlace, Option<Preview>)>,
    /// When scrolling at the edges last advanced.
    pub(super) scrolled_at: Duration,
    /// How far below the pressed row's top the press was: a single row slides held there.
    pub(super) grab: f32,
}

impl Drag {
    pub(super) fn new(row: u64, origin: Vec2, selection: bool, now: Duration) -> Self {
        Self {
            row,
            origin,
            selection,
            started: false,
            cancelled: false,
            target: None,
            scrolled_at: now,
            grab: 0.0,
        }
    }
}

/// What a list keeps between frames: folded rows and their animations, the selection and the
/// active row, the drag in progress, the scroll position, and the layout of the last frame.
/// Keep one per list.
///
/// Rows are referred to by the application's keys ([`ListItem::id`]); call
/// [`ListState::retain`] when rows go away for good.
#[derive(Clone, Debug, Default)]
pub struct ListState {
    pub(super) scroll: ScrollState,
    pub(super) folded: HashSet<u64>,
    /// Advanced whenever a row folds or unfolds, or a folded one is forgotten.
    fold_revision: u64,
    pub(super) folds: Vec<Fold>,
    pub(super) selected: HashSet<u64>,
    pub(super) active: Option<u64>,
    /// Where Shift ranges start: the row clicked last without Shift.
    pub(super) anchor: Option<u64>,
    pub(super) drag: Option<Drag>,
    /// The rows of the current or last drag, and their subtrees as item index ranges.
    pub(super) dragged: Vec<u64>,
    pub(super) dragged_ranges: Vec<(usize, usize)>,
    /// While a single row slides, the place it leaves (see the `drag` module).
    pub(super) lift: Option<Gap>,
    /// While a single row slides, the gaps opening and closing where it would land.
    pub(super) gaps: Vec<Gap>,
    /// While a single row slides, the level it would land at.
    pub(super) drag_depth: Option<u16>,
    /// The last click, for double clicks.
    pub(super) last_click: Option<(u64, Duration)>,
    /// The row being renamed, and whether its field has started editing.
    pub(super) renaming: Option<(u64, bool)>,
    /// The text of the rename in progress, or of the last one: its storage stays.
    pub(super) rename_text: String,
    /// Whether the field of the rename in progress was drawn this frame.
    pub(super) rename_drawn: bool,
    /// The row a rename kept a new name for this frame.
    pub(super) renamed: Option<u64>,
    /// The row to scroll to the middle of the list when it next lays out.
    pub(super) centering: Option<u64>,
    /// The layout of this frame (see the `layout` module), its height, and scratch space.
    pub(super) rows: Vec<Row>,
    pub(super) height: f32,
    pub(super) groups: Vec<Group>,
    pub(super) stack: Vec<usize>,
}

impl ListState {
    /// Nothing folded, selected or scrolled.
    pub fn new() -> Self {
        Self::default()
    }

    /// `true` when `id` is folded: its children are hidden.
    pub fn is_folded(&self, id: u64) -> bool {
        self.folded.contains(&id)
    }

    /// Folds or unfolds `id` at once, without animation: restoring a saved state.
    pub fn set_folded(&mut self, id: u64, folded: bool) {
        self.folds.retain(|fold| fold.id != id);
        let changed = if folded {
            self.folded.insert(id)
        } else {
            self.folded.remove(&id)
        };
        if changed {
            self.fold_revision += 1;
        }
    }

    /// The folded rows, in no order.
    pub fn folded(&self) -> impl Iterator<Item = u64> + '_ {
        self.folded.iter().copied()
    }

    /// The revision of the folds: it changes whenever a row folds or unfolds, or a folded one
    /// is forgotten ([`ListState::retain`]), so that what saves them compares it alone.
    pub fn fold_revision(&self) -> u64 {
        self.fold_revision
    }

    /// `true` when `id` is selected.
    pub fn is_selected(&self, id: u64) -> bool {
        self.selected.contains(&id)
    }

    /// The selected rows, in no particular order.
    pub fn selected(&self) -> impl Iterator<Item = u64> + '_ {
        self.selected.iter().copied()
    }

    /// Selects `id` or deselects it, leaving the others as they are.
    pub fn set_selected(&mut self, id: u64, selected: bool) {
        if selected {
            self.selected.insert(id);
        } else {
            self.selected.remove(&id);
        }
    }

    /// Deselects every row; no row is active anymore.
    pub fn clear_selection(&mut self) {
        self.selected.clear();
        self.active = None;
    }

    /// The active row: the one clicked last, the one the keyboard moves from.
    pub fn active(&self) -> Option<u64> {
        self.active
    }

    /// Makes `id` the active row (selecting it), or no row.
    pub fn set_active(&mut self, id: Option<u64>) {
        if let Some(id) = id {
            self.selected.insert(id);
            self.anchor = Some(id);
        }
        self.active = id;
    }

    /// Renames row `id`: a text field over its label, starting with `text` all selected. Enter
    /// or a press elsewhere keeps the text ([`ListResponse::renamed`](super::ListResponse::renamed)),
    /// and so does the row's folding or scrolling out of sight; Escape, or the row's going for
    /// good ([`ListState::retain`]), ends it without a change.
    pub fn rename(&mut self, id: u64, text: &str) {
        text.clone_into(&mut self.rename_text);
        self.renaming = Some((id, false));
    }

    /// The row being renamed.
    pub fn renaming(&self) -> Option<u64> {
        self.renaming.map(|(id, _)| id)
    }

    /// The text of the rename in progress, or the name the last one kept.
    pub fn rename_text(&self) -> &str {
        &self.rename_text
    }

    /// Ends the rename in progress without a change.
    pub fn cancel_rename(&mut self) {
        self.renaming = None;
    }

    /// Scrolls the list to show row `id` in its middle, as far as it scrolls, when it next
    /// lays out: a row hidden inside a folded one shows only once the application unfolds it.
    pub fn center(&mut self, id: u64) {
        self.centering = Some(id);
    }

    /// The rows of the drag in progress, or of the last drop, in display order: a dragged
    /// selection lists its topmost rows (their children move with them).
    pub fn dragged(&self) -> &[u64] {
        &self.dragged
    }

    /// `true` while rows are being dragged.
    pub fn is_dragging(&self) -> bool {
        self.drag
            .is_some_and(|drag| drag.started && !drag.cancelled)
    }

    /// The scroll position: read it, or scroll the list.
    pub fn scroll(&mut self) -> &mut ScrollState {
        &mut self.scroll
    }

    /// Forgets the rows `keep` refuses: deleted rows leave the selection and the folds.
    pub fn retain(&mut self, mut keep: impl FnMut(u64) -> bool) {
        self.selected.retain(|id| keep(*id));
        let folded = self.folded.len();
        self.folded.retain(|id| keep(*id));
        if self.folded.len() != folded {
            self.fold_revision += 1;
        }
        self.folds.retain(|fold| keep(fold.id));
        for row in [&mut self.active, &mut self.anchor] {
            if row.is_some_and(|id| !keep(id)) {
                *row = None;
            }
        }
        if self.renaming.is_some_and(|(id, _)| !keep(id)) {
            self.renaming = None;
        }
    }

    /// Folds or unfolds `id` with an animation, from where a running one is.
    pub(super) fn fold_animated(&mut self, id: u64, folded: bool) {
        if self.folded.contains(&id) == folded {
            return;
        }
        let from = match self.folds.iter().position(|fold| fold.id == id) {
            Some(index) => self.folds.swap_remove(index).current,
            None if folded => 1.0,
            None => 0.0,
        };
        self.set_folded(id, folded);
        self.folds.push(Fold {
            id,
            from,
            current: from,
            start: None,
        });
    }

    /// Folds or unfolds the row at `index` with an animation, and every row of its subtree
    /// at once.
    pub(super) fn fold_subtree(&mut self, items: &[ListItem<'_>], index: usize, folded: bool) {
        let end = subtree_end(items, index);
        for inner in index + 1..end {
            let is_parent = items
                .get(inner + 1)
                .is_some_and(|next| next.depth > items[inner].depth);
            if is_parent {
                self.set_folded(items[inner].id, folded);
            }
        }
        self.fold_animated(items[index].id, folded);
    }

    /// The rows shown and not leaving with a closing fold, in display order: the rows the
    /// keyboard and ranges walk through.
    pub(super) fn visible(&self) -> impl Iterator<Item = &Row> + '_ {
        self.rows.iter().filter(|row| !row.leaving)
    }

    /// The position of `id` among [`ListState::visible`] rows.
    fn position(&self, id: u64) -> Option<usize> {
        self.visible().position(|row| row.id == id)
    }

    /// Selects `id` alone and makes it active. Returns whether anything changed.
    pub(super) fn select_only(&mut self, id: u64) -> bool {
        let unchanged =
            self.selected.len() == 1 && self.selected.contains(&id) && self.active == Some(id);
        self.selected.clear();
        self.selected.insert(id);
        self.active = Some(id);
        self.anchor = Some(id);
        !unchanged
    }

    /// Adds `id` to the selection and makes it active, or removes it.
    pub(super) fn toggle(&mut self, id: u64) -> bool {
        if self.selected.remove(&id) {
            if self.active == Some(id) {
                self.active = None;
            }
        } else {
            self.selected.insert(id);
            self.active = Some(id);
        }
        self.anchor = Some(id);
        true
    }

    /// Adds `id` to the selection, the active row staying (Alt+click). Returns whether it was
    /// not selected.
    pub(super) fn add(&mut self, id: u64) -> bool {
        self.selected.insert(id)
    }

    /// Selects the visible rows from the anchor to `to` (added to the selection with `add`)
    /// and makes `to` active.
    pub(super) fn select_range(&mut self, to: u64, add: bool) -> bool {
        let (Some(start), Some(end)) = (
            self.anchor.and_then(|anchor| self.position(anchor)),
            self.position(to),
        ) else {
            return self.select_only(to);
        };
        if !add {
            self.selected.clear();
        }
        let (first, last) = (start.min(end), start.max(end));
        let rows = self.rows.iter().filter(|row| !row.leaving);
        self.selected
            .extend(rows.skip(first).take(last - first + 1).map(|row| row.id));
        self.active = Some(to);
        true
    }

    /// Selects every row. While a search found rows, the selection becomes those rows, not
    /// what they lie under: what the search hides leaves it, so that what acts on the selection
    /// next acts on the rows shown. Returns whether the selection changed.
    pub(super) fn select_all(&mut self, items: &[ListItem<'_>]) -> bool {
        let before = self.selected.len();
        let searched = items.iter().any(|item| item.found);
        let all = items
            .iter()
            .filter(|item| item.found || !searched)
            .map(|item| item.id);
        let mut left = false;
        if searched {
            let kept = all.clone().filter(|id| self.selected.contains(id)).count();
            left = kept != before;
            self.selected.clear();
            if self
                .active
                .is_some_and(|active| !all.clone().any(|id| id == active))
            {
                self.active = None;
            }
        }
        self.selected.extend(all.clone());
        if self.active.is_none() {
            self.active = all.clone().next();
        }
        left || self.selected.len() != before
    }

    /// Moves the active row to the next visible row (or the previous one), selecting it
    /// alone, or extending the selection from the anchor.
    pub(super) fn step(&mut self, forward: bool, extend: bool, selection: ListSelection) -> bool {
        if selection == ListSelection::None {
            return false;
        }
        let count = self.visible().count();
        if count == 0 {
            return false;
        }
        let target = match self.active.and_then(|id| self.position(id)) {
            Some(index) if forward => (index + 1).min(count - 1),
            Some(index) => index.saturating_sub(1),
            None if forward => 0,
            None => count - 1,
        };
        let Some(id) = self.visible().nth(target).map(|row| row.id) else {
            return false;
        };
        if extend && selection == ListSelection::Multiple {
            self.select_range(id, false)
        } else {
            self.select_only(id)
        }
    }

    /// Unfolds the active row, or goes to its first child when it is unfolded.
    pub(super) fn unfold_or_enter(
        &mut self,
        items: &[ListItem<'_>],
        selection: ListSelection,
    ) -> bool {
        let Some(row) = self.active_row() else {
            return false;
        };
        let item = &items[row.item];
        if !row.parent {
            return false;
        }
        if self.folded.contains(&item.id) {
            self.fold_animated(item.id, false);
            return false;
        }
        match items.get(row.item + 1) {
            Some(child) if selection != ListSelection::None => self.select_only(child.id),
            _ => false,
        }
    }

    /// Folds the active row, or goes to its parent when it is folded or has no children.
    pub(super) fn fold_or_leave(
        &mut self,
        items: &[ListItem<'_>],
        selection: ListSelection,
    ) -> bool {
        let Some(row) = self.active_row() else {
            return false;
        };
        let item = &items[row.item];
        if row.parent && !self.folded.contains(&item.id) {
            self.fold_animated(item.id, true);
            return false;
        }
        let parent = items[..row.item]
            .iter()
            .rev()
            .find(|other| other.depth < item.depth);
        match parent {
            Some(parent) if selection != ListSelection::None => self.select_only(parent.id),
            _ => false,
        }
    }

    /// The active row, when it is visible.
    fn active_row(&self) -> Option<Row> {
        let id = self.active?;
        self.visible().find(|row| row.id == id).copied()
    }

    /// Scrolls row `centering` asked for to the middle of a view `view_height` high. Rows lie
    /// where they go from the first frame of a fold's animation: a row unfolded as it is asked
    /// for is centered at once.
    pub(super) fn center_asked(&mut self, row_height: f32, view_height: f32) {
        let Some(id) = self.centering.take() else {
            return;
        };
        let Some(top) = self.visible().find(|row| row.id == id).map(|row| row.top) else {
            return;
        };
        let overflow = (self.height - view_height).max(0.0);
        let y = (top + row_height * 0.5 - view_height * 0.5).clamp(0.0, overflow);
        let offset = self.scroll.offset();
        self.scroll.set_offset(Vec2::new(offset.x, y));
    }

    /// Scrolls the least that shows the active row in a viewport `view_height` high.
    pub(super) fn reveal_active(&mut self, row_height: f32, view_height: f32) {
        let Some(top) = self.active_row().map(|row| row.top) else {
            return;
        };
        let offset = self.scroll.offset();
        let y = if top < offset.y {
            top
        } else if top + row_height > offset.y + view_height {
            top + row_height - view_height
        } else {
            return;
        };
        self.scroll.set_offset(Vec2::new(offset.x, y.max(0.0)));
    }

    /// Lists the dragged rows: the selection's topmost rows when the press was on a selected
    /// row, else the pressed row; and the item ranges of their subtrees (in a `tree`).
    pub(super) fn collect_dragged(
        &mut self,
        items: &[ListItem<'_>],
        tree: bool,
        pressed: u64,
        selection: bool,
    ) {
        self.dragged.clear();
        self.dragged_ranges.clear();
        let mut index = 0;
        while index < items.len() {
            let id = items[index].id;
            let taken = if selection {
                self.selected.contains(&id)
            } else {
                id == pressed
            };
            if taken {
                let end = if tree {
                    subtree_end(items, index)
                } else {
                    index + 1
                };
                self.dragged.push(id);
                self.dragged_ranges.push((index, end));
                index = end;
            } else {
                index += 1;
            }
        }
    }
}
