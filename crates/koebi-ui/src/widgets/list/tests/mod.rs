//! Tests of lists: layout, folds, selection and the keyboard; [`folds`] tests folds that
//! animate, [`drag`] dragging rows, [`rows`] what lists do for rows of their own, and
//! [`previews`] rows that show previews.

use core::time::Duration;

use koebi_core::input::{CursorShape, Modifiers};
use koebi_core::{Rect, Vec2};
use koebi_design::value::Curve;
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_tokens::{component, semantic};

use super::layout::{Row, decimal};
use super::*;
use crate::{Input, PointerButton, Styles, UiState};

mod drag;
mod folds;
mod previews;
mod rows;
mod slide;

const LIST_ID: WidgetId = WidgetId::new("outliner");

/// The rows' height: one interface unit.
const ROW: f32 = 20.0;

/// A scene tree: a parent with a folding child, and a second top-level row.
fn items() -> Vec<ListItem<'static>> {
    vec![
        ListItem::new(1, "Scene"),
        ListItem::new(2, "Camera").with_depth(1),
        ListItem::new(3, "Lights").with_depth(1),
        ListItem::new(4, "Sun").with_depth(2),
        ListItem::new(5, "Fill").with_depth(2),
        ListItem::new(6, "Cube").with_depth(1),
        ListItem::new(7, "Notes"),
    ]
}

/// The primary modifier of the platform the tests run on.
fn primary() -> Modifiers {
    if cfg!(any(target_os = "macos", target_os = "ios")) {
        Modifiers::LEFT_GUI
    } else {
        Modifiers::LEFT_CTRL
    }
}

fn style() -> ListStyle {
    crate::test_styles().list
}

/// Lays `items` out at `now` (milliseconds).
fn lay_out(state: &mut ListState, items: &[ListItem<'_>], tree: bool, now: Duration) -> bool {
    state.lay_out(items, tree, ROW, now, &style())
}

fn ids(state: &ListState) -> Vec<u64> {
    state.rows.iter().map(|row| row.id).collect()
}

fn tops(state: &ListState) -> Vec<f32> {
    state.rows.iter().map(|row| row.top).collect()
}

fn row_of(state: &ListState, id: u64) -> Row {
    *state.rows.iter().find(|row| row.id == id).unwrap()
}

/// Accepts rows into `containers` only (every row when empty), a drop on a row of `members`
/// going into its container; lands a single row at `landing` when given; drags no row of
/// `fixed`. Draws a toggle one row wide at the end of each row and records the rows whose
/// toggle was clicked. A folded row holds what `summary` counts.
#[derive(Clone, Default)]
struct Rules {
    containers: Vec<u64>,
    /// Rows and the container a drop on them goes into.
    members: Vec<(u64, u64)>,
    landing: Option<Landing>,
    fixed: Vec<u64>,
    /// Rows no drop goes before, after or into.
    refused: Vec<u64>,
    /// Rows whose previews take drops.
    onto: Vec<u64>,
    toggled: Vec<u64>,
    /// Rows that may not be picked.
    unpickable: Vec<u64>,
    /// Where the room for the end items of the last row drawn stops.
    end: f32,
    /// What each folded row holds.
    summary: RowSummary,
}

impl ListDelegate for Rules {
    fn can_drag(&self, row: u64) -> bool {
        !self.fixed.contains(&row)
    }

    fn can_pick(&self, row: u64) -> bool {
        !self.unpickable.contains(&row)
    }

    fn drop_at(&mut self, _dragged: &[u64], place: DropPlace) -> Option<DropPlace> {
        let id = place.row();
        if let DropPlace::OnPreview(_) = place {
            return self.onto.contains(&id).then_some(place);
        }
        if self.refused.contains(&id) {
            return None;
        }
        if let Some(&(_, container)) = self.members.iter().find(|(member, _)| *member == id) {
            return Some(DropPlace::Into(container));
        }
        match place {
            DropPlace::Into(id) => {
                (self.containers.is_empty() || self.containers.contains(&id)).then_some(place)
            }
            DropPlace::Before(_) | DropPlace::After(_) | DropPlace::OnPreview(_) => Some(place),
        }
    }

    fn lands(&self, _dragged: u64, place: DropPlace) -> Landing {
        self.landing.unwrap_or(Landing::moved(place))
    }

    fn summarize_folded(&mut self, _item: &ListItem<'_>, summary: &mut RowSummary) {
        *summary = self.summary;
    }

    fn row_end(&mut self, ui: &mut Ui<'_>, item: &ListItem<'_>, rect: Rect) -> f32 {
        self.end = rect.max.x;
        let toggle = Rect::from_min_max(Vec2::new(rect.max.x - ROW, rect.min.y), rect.max);
        if ui
            .interact(WidgetId::new("visible").with(item.id), toggle)
            .clicked
        {
            self.toggled.push(item.id);
        }
        ROW
    }
}

struct Harness {
    state: UiState,
    list: ListState,
    input: Input,
    styles: Styles,
    items: Vec<ListItem<'static>>,
    options: ListOptions,
    rules: Rules,
    rect: Rect,
    scene: Scene,
}

impl Harness {
    /// A list showing every row of [`items`] (seven rows, 140 high).
    fn new(options: ListOptions) -> Self {
        Self::with_height(options, 160.0)
    }

    fn with_height(options: ListOptions, height: f32) -> Self {
        let mut harness = Self {
            state: UiState::new(),
            list: ListState::new(),
            input: Input::new(),
            styles: crate::test_styles(),
            items: items(),
            options,
            rules: Rules::default(),
            rect: Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, height)),
            scene: Scene::new(),
        };
        assert_eq!(harness.styles.list.row_height, ROW);
        harness.frame();
        harness
    }

    fn frame(&mut self) -> ListResponse {
        self.scene.clear();
        let response = {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            ui.list(
                LIST_ID,
                self.rect,
                &mut self.list,
                &self.items,
                &self.options,
                &mut self.rules,
            )
        };
        self.input.end_frame();
        response
    }

    /// A click at `at`; returns the response of the frame that saw it.
    fn click(&mut self, at: Vec2) -> ListResponse {
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.input.primary_button(false, at);
        self.frame()
    }

    /// Lets every fold animation finish: the next frame starts them, a later one ends them.
    fn settle(&mut self) {
        self.frame();
        self.input
            .set_time(self.input.time() + Duration::from_secs(10));
        self.frame();
    }

    /// The middle of the row at `position`, right of its label.
    fn row(position: u16) -> Vec2 {
        Vec2::new(150.0, ROW * f32::from(position) + ROW * 0.5)
    }

    /// The middle of the fold arrow of the row at `position`, `depth` deep.
    fn arrow(&self, position: u16, depth: u16) -> Vec2 {
        let style = self.styles.list;
        let x = style.padding + style.indent * (f32::from(depth) + 0.5);
        Vec2::new(x, ROW * f32::from(position) + ROW * 0.5)
    }

    fn selected(&self) -> Vec<u64> {
        let mut selected: Vec<u64> = self.list.selected().collect();
        selected.sort_unstable();
        selected
    }

    /// Presses the row at `from` and moves the pointer to `to`, past the drag threshold.
    fn drag_to(&mut self, from: Vec2, to: Vec2) {
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.input.pointer_moved(to);
        self.frame();
    }
}

#[test]
fn rows_follow_the_items_one_row_apart() {
    let mut state = ListState::new();
    let items = items();
    assert!(!lay_out(&mut state, &items, true, Duration::ZERO));
    assert_eq!(ids(&state), [1, 2, 3, 4, 5, 6, 7]);
    assert_eq!(tops(&state), [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0]);
    assert_eq!(state.height, 140.0);
    let parents: Vec<u64> = state
        .rows
        .iter()
        .filter(|row| row.parent)
        .map(|row| row.id)
        .collect();
    assert_eq!(parents, [1, 3]);
}

#[test]
fn folded_rows_hide_their_subtree_and_count_it() {
    let mut state = ListState::new();
    let items = items();
    state.set_folded(3, true);
    lay_out(&mut state, &items, true, Duration::ZERO);
    assert_eq!(ids(&state), [1, 2, 3, 6, 7]);
    assert_eq!(row_of(&state, 3).hidden, 2);
    assert_eq!(state.height, 100.0);
    // Folding the parent hides everything below it, the folded child included.
    state.set_folded(1, true);
    lay_out(&mut state, &items, true, Duration::ZERO);
    assert_eq!(ids(&state), [1, 7]);
    assert_eq!(row_of(&state, 1).hidden, 5);
    assert!(state.is_folded(3));
}

#[test]
fn flat_lists_ignore_depths() {
    let mut state = ListState::new();
    let items = items();
    state.set_folded(1, true);
    lay_out(&mut state, &items, false, Duration::ZERO);
    assert_eq!(ids(&state), [1, 2, 3, 4, 5, 6, 7]);
    assert!(state.rows.iter().all(|row| !row.parent && row.hidden == 0));
}

#[test]
fn a_click_selects_a_row_and_makes_it_active() {
    let mut harness = Harness::new(ListOptions::TREE);
    let response = harness.click(Harness::row(2));
    assert!(response.selection_changed);
    assert_eq!(harness.selected(), [3]);
    assert_eq!(harness.list.active(), Some(3));
    harness.click(Harness::row(1));
    assert_eq!(harness.selected(), [2]);
    assert_eq!(harness.list.active(), Some(2));
}

#[test]
fn ctrl_adds_and_removes_rows_and_shift_selects_a_range() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.click(Harness::row(1));
    harness.input.set_modifiers(Modifiers::LEFT_SHIFT);
    harness.click(Harness::row(5));
    assert_eq!(harness.selected(), [2, 3, 4, 5, 6]);
    assert_eq!(harness.list.active(), Some(6));
    harness.input.set_modifiers(primary());
    harness.click(Harness::row(3));
    assert_eq!(harness.selected(), [2, 3, 5, 6]);
    harness.click(Harness::row(6));
    assert_eq!(harness.selected(), [2, 3, 5, 6, 7]);
    assert_eq!(harness.list.active(), Some(7));
    harness.input.set_modifiers(Modifiers::NONE);
    harness.click(Harness::row(0));
    assert_eq!(harness.selected(), [1]);
}

#[test]
fn a_click_on_a_row_of_the_selection_selects_it_alone() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.click(Harness::row(1));
    harness.input.set_modifiers(primary());
    harness.click(Harness::row(2));
    harness.input.set_modifiers(Modifiers::NONE);
    // The press keeps the selection (it could start a drag); the click selects the row.
    harness.input.pointer_moved(Harness::row(2));
    harness.frame();
    harness.input.primary_button(true, Harness::row(2));
    harness.frame();
    assert_eq!(harness.selected(), [2, 3]);
    harness.input.primary_button(false, Harness::row(2));
    harness.frame();
    assert_eq!(harness.selected(), [3]);
}

#[test]
fn a_click_on_the_empty_space_clears_the_selection() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.list.set_folded(1, true);
    harness.click(Harness::row(0));
    assert_eq!(harness.selected(), [1]);
    let response = harness.click(Vec2::new(150.0, 100.0));
    assert!(response.selection_changed);
    assert_eq!(harness.selected(), Vec::<u64>::new());
    assert_eq!(harness.list.active(), None);
}

#[test]
fn the_fold_arrow_folds_on_the_press() {
    // Regression test: it waited for the release, which panels do not.
    let mut harness = Harness::new(ListOptions::TREE);
    harness.input.primary_button(true, harness.arrow(2, 1));
    harness.frame();
    assert!(harness.list.is_folded(3));
    // The release changes nothing.
    harness.input.primary_button(false, harness.arrow(2, 1));
    harness.frame();
    assert!(harness.list.is_folded(3));
}

#[test]
fn folds_are_quicker_than_panels() {
    let styles = crate::test_styles();
    assert!(styles.list.expand < styles.collapsible_panel.expand.0);
    assert!(styles.list.collapse < styles.collapsible_panel.collapse.0);
}

#[test]
fn tree_lines_stay_in_a_theme_without_borders() {
    // Regression test: they took the width of the borders of controls, and vanished with them.
    let mut design = koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).unwrap();
    design
        .set_value(
            koebi_design::Scope::Global,
            semantic::BORDER_WIDTH_THIN,
            0.0,
        )
        .unwrap();
    assert!(Styles::resolve(&design).list.line_width > 0.0);
}

#[test]
fn the_fold_arrow_folds_without_selecting() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.click(harness.arrow(2, 1));
    assert!(harness.list.is_folded(3));
    assert_eq!(harness.selected(), Vec::<u64>::new());
    // Folds animate: the next frames are asked for until they are done.
    assert!(harness.state.redraw_at().is_some());
    harness.settle();
    assert_eq!(ids(&harness.list), [1, 2, 3, 6, 7]);
    assert_eq!(harness.state.redraw_at(), None);
    // Shift folds and unfolds the whole subtree.
    harness.input.set_modifiers(Modifiers::LEFT_SHIFT);
    harness.click(harness.arrow(2, 1));
    harness.settle();
    assert!(!harness.list.is_folded(3));
    harness.click(harness.arrow(0, 0));
    harness.settle();
    assert_eq!(ids(&harness.list), [1, 7]);
    assert!(harness.list.is_folded(3));
    harness.click(harness.arrow(0, 0));
    harness.settle();
    assert_eq!(ids(&harness.list), [1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn items_at_the_end_of_rows_take_their_clicks() {
    let mut harness = Harness::new(ListOptions::TREE);
    let style = harness.styles.list;
    let end = 200.0 - style.padding.max(harness.styles.scroll.margin);
    harness.click(Vec2::new(end - ROW * 0.5, ROW * 2.5));
    assert_eq!(harness.rules.toggled, [3]);
    assert_eq!(harness.selected(), Vec::<u64>::new());
}

#[test]
fn items_at_the_end_of_rows_stay_clear_of_the_scrollbar() {
    // Regression test: the scrollbar lies over the rows, and took the clicks on their last pixels.
    let mut harness = Harness::with_height(ListOptions::TREE, 3.0 * ROW);
    harness.frame();
    // The strip the scrollbar grabs lies along the right edge.
    assert!(harness.rules.end <= 200.0 - harness.styles.scroll.margin);
    let at = Vec2::new(harness.rules.end - 0.5, ROW * 2.5);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.click(at);
    harness.frame();
    assert_eq!(harness.rules.toggled, [3]);
}

#[test]
fn two_quick_clicks_are_a_double_click() {
    let mut harness = Harness::new(ListOptions::TREE);
    let double = harness.styles.list.double_click;
    harness.input.set_time(Duration::from_secs(1));
    assert_eq!(harness.click(Harness::row(1)).double_clicked, None);
    harness.input.set_time(Duration::from_secs(1) + double / 2);
    assert_eq!(harness.click(Harness::row(1)).double_clicked, Some(2));
    // A third click starts over, and so does a slow second click.
    harness.input.set_time(Duration::from_secs(1) + double);
    assert_eq!(harness.click(Harness::row(1)).double_clicked, None);
    harness.input.set_time(Duration::from_secs(5));
    assert_eq!(harness.click(Harness::row(1)).double_clicked, None);
}

#[test]
fn a_secondary_press_selects_the_row_and_asks_for_a_menu() {
    let mut harness = Harness::new(ListOptions::TREE);
    let at = Harness::row(2);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.button(PointerButton::Secondary, true, at);
    let response = harness.frame();
    assert_eq!(
        response.context_menu,
        Some(ListContextMenu { at, row: Some(3) })
    );
    assert_eq!(harness.selected(), [3]);
    harness.input.button(PointerButton::Secondary, false, at);
    harness.frame();
    // On the empty space: a menu for the list itself.
    harness.list.set_folded(1, true);
    let empty = Vec2::new(150.0, 120.0);
    harness.input.pointer_moved(empty);
    harness.frame();
    harness.input.button(PointerButton::Secondary, true, empty);
    let response = harness.frame();
    assert_eq!(
        response.context_menu,
        Some(ListContextMenu {
            at: empty,
            row: None
        })
    );
}

#[test]
fn the_keyboard_walks_rows_folds_and_selects_all() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.input.pointer_moved(Harness::row(0));
    harness.frame();
    let press = |harness: &mut Harness, action: &'static ActionDef| {
        harness.input.trigger(action);
        harness.frame();
    };
    // From no active row, the first one; then down to Lights.
    for _ in 0..3 {
        press(&mut harness, &LIST_NEXT);
    }
    assert_eq!(harness.list.active(), Some(3));
    assert_eq!(harness.selected(), [3]);
    press(&mut harness, &LIST_FOLD);
    harness.settle();
    assert!(harness.list.is_folded(3));
    // Folded: Left goes to the parent; Right goes into an unfolded row.
    press(&mut harness, &LIST_FOLD);
    assert_eq!(harness.list.active(), Some(1));
    press(&mut harness, &LIST_UNFOLD);
    assert_eq!(harness.list.active(), Some(2));
    press(&mut harness, &LIST_EXTEND_NEXT);
    assert_eq!(harness.selected(), [2, 3]);
    press(&mut harness, &LIST_NEXT);
    press(&mut harness, &LIST_PREVIOUS);
    assert_eq!(harness.list.active(), Some(3));
    press(&mut harness, &LIST_UNFOLD);
    harness.settle();
    assert!(!harness.list.is_folded(3));
    press(&mut harness, &LIST_SELECT_ALL);
    assert_eq!(harness.selected(), [1, 2, 3, 4, 5, 6, 7]);
    // Away from the list, its keys do nothing.
    harness.input.pointer_moved(Vec2::new(500.0, 50.0));
    harness.frame();
    press(&mut harness, &LIST_PREVIOUS);
    assert_eq!(harness.list.active(), Some(3));
}

#[test]
fn select_all_takes_the_rows_a_search_found_and_not_what_they_lie_under() {
    // Regression test (#360): Select all took every row while a search hid most of them.
    let mut harness = Harness::new(ListOptions::TREE);
    // A row selected and active before the search, which the search hides.
    let hidden = harness.items[6].id;
    harness.list.set_selected(hidden, true);
    harness.list.set_active(Some(hidden));
    for index in [2, 4] {
        harness.items[index] = harness.items[index].with_found(true);
    }
    harness.input.pointer_moved(Harness::row(0));
    harness.frame();
    harness.input.trigger(&LIST_SELECT_ALL);
    harness.frame();
    let found: Vec<u64> = [2, 4].map(|index| harness.items[index].id).to_vec();
    assert_eq!(harness.selected(), found);
    assert_eq!(harness.list.active(), found.first().copied());
}

#[test]
fn the_keyboard_scrolls_to_the_active_row() {
    let mut harness = Harness::with_height(ListOptions::TREE, 100.0);
    harness.input.pointer_moved(Harness::row(0));
    harness.frame();
    // From no active row, Up goes to the last one, below the view.
    harness.input.trigger(&LIST_PREVIOUS);
    harness.frame();
    assert_eq!(harness.list.active(), Some(7));
    assert_eq!(harness.list.scroll().offset().y, 40.0);
}

#[test]
fn folded_rows_show_how_many_rows_they_hide() {
    let glyphs = |counts: bool| {
        let mut harness = Harness::new(ListOptions {
            counts,
            ..ListOptions::TREE
        });
        harness.state.set_fonts(Fonts::with_embedded());
        harness.list.set_folded(1, true);
        harness.frame();
        harness.scene.glyph_count()
    };
    // "5" after Scene: the five rows below it.
    assert_eq!(glyphs(true), glyphs(false) + 1);
}

#[test]
fn decimal_writes_counts() {
    let mut digits = [0; 20];
    assert_eq!(decimal(0, &mut digits), "0");
    assert_eq!(decimal(1234, &mut digits), "1234");
    assert_eq!(decimal(usize::MAX, &mut digits), usize::MAX.to_string());
}

#[test]
fn retain_forgets_rows_that_went_away() {
    let mut state = ListState::new();
    state.set_folded(3, true);
    state.set_active(Some(4));
    state.set_selected(5, true);
    state.retain(|id| id != 4 && id != 3);
    assert!(!state.is_folded(3));
    assert_eq!(state.active(), None);
    assert_eq!(state.selected().collect::<Vec<_>>(), [5]);
}
