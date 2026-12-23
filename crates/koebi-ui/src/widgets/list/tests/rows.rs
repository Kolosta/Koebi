//! Tests of what lists do for rows that show something of their own (the Outliner): Alt,
//! secondary presses that leave the selection, the row a click reports, renaming, dimmed rows,
//! found rows, dots, centering.

use super::*;

#[test]
fn a_click_reports_the_row_it_selected_or_deselected() {
    let mut harness = Harness::new(ListOptions::TREE);
    assert_eq!(harness.click(Harness::row(1)).clicked, Some(2));
    harness.input.set_modifiers(primary());
    harness.input.set_time(Duration::from_secs(5));
    let response = harness.click(Harness::row(1));
    assert_eq!(response.clicked, Some(2));
    assert!(!harness.list.is_selected(2));
    // A flat list without selection reports none.
    let mut harness = Harness::new(ListOptions {
        selection: ListSelection::None,
        ..ListOptions::LIST
    });
    assert_eq!(harness.click(Harness::row(1)).clicked, None);
}

#[test]
fn a_row_asked_for_scrolls_to_the_middle_as_far_as_the_list_scrolls() {
    // Seven rows, 140 high, in a view 100 high: the list scrolls 40 at most.
    let mut harness = Harness::with_height(ListOptions::TREE, 100.0);
    let mut centered = |id: u64| {
        harness.list.center(id);
        harness.frame();
        harness.list.scroll().offset().y
    };
    // The fourth row's middle, 70 down, in the view's middle, 50 down.
    assert_eq!(centered(4), 20.0);
    assert_eq!(centered(7), 40.0);
    assert_eq!(centered(1), 0.0);
    // A row inside a folded one does not show: the list stays where it was.
    harness.list.set_folded(3, true);
    harness.settle();
    harness.list.center(4);
    harness.frame();
    assert_eq!(harness.list.scroll().offset().y, 0.0);
    // Unfolded as it is asked for, it is centered where its fold puts it once open.
    harness.list.set_folded(3, false);
    harness.list.center(7);
    harness.settle();
    assert_eq!(harness.list.scroll().offset().y, 40.0);
}

#[test]
fn a_list_may_leave_its_selection_to_a_secondary_press() {
    let mut harness = Harness::new(ListOptions {
        secondary_selects: false,
        ..ListOptions::TREE
    });
    harness.click(Harness::row(0));
    let at = Harness::row(2);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.button(PointerButton::Secondary, true, at);
    let response = harness.frame();
    // The menu is about the row pressed; the selection stays as it was.
    assert_eq!(
        response.context_menu,
        Some(ListContextMenu { at, row: Some(3) })
    );
    assert!(!response.selection_changed);
    assert_eq!(harness.selected(), [1]);
    assert_eq!(harness.list.active(), Some(1));
}

#[test]
fn alt_adds_a_row_and_leaves_the_active_one() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.click(Harness::row(1));
    harness.input.set_modifiers(Modifiers::LEFT_ALT);
    let response = harness.click(Harness::row(5));
    assert!(response.selection_changed);
    assert_eq!(harness.selected(), [2, 6]);
    assert_eq!(harness.list.active(), Some(2));
    // A Shift range still starts from the row clicked last without Shift.
    harness.input.set_modifiers(Modifiers::LEFT_SHIFT);
    harness.click(Harness::row(3));
    assert_eq!(harness.selected(), [2, 3, 4]);
}

#[test]
fn a_rename_keeps_what_was_typed_on_enter_and_nothing_on_escape() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.list.rename(3, "Lights");
    harness.frame();
    assert_eq!(harness.list.renaming(), Some(3));
    // The whole name is selected: typing replaces it.
    harness.input.typed("Lamps");
    harness.frame();
    assert_eq!(harness.list.rename_text(), "Lamps");
    harness
        .input
        .trigger(&crate::widgets::text_field::TEXT_CONFIRM);
    let response = harness.frame();
    assert_eq!(response.renamed, Some(3));
    assert_eq!(harness.list.rename_text(), "Lamps");
    assert_eq!(harness.list.renaming(), None);
    assert_eq!(harness.frame().renamed, None);
    // Escape ends the rename without a name.
    harness.list.rename(6, "Cube");
    harness.frame();
    harness.input.typed("Box");
    harness.frame();
    harness
        .input
        .trigger(&crate::widgets::text_field::TEXT_CANCEL);
    let response = harness.frame();
    assert_eq!(response.renamed, None);
    assert_eq!(harness.list.renaming(), None);
}

#[test]
fn a_rename_ends_with_its_row_and_a_row_out_of_sight_keeps_its_text() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.list.rename(4, "Sun");
    harness.frame();
    harness.input.typed("Moon");
    harness.frame();
    // Folded away, the row no longer shows: what was typed stays, as a field no longer shown.
    harness.list.set_folded(3, true);
    let response = harness.frame();
    assert_eq!(response.renamed, Some(4));
    assert_eq!(harness.list.rename_text(), "Moon");
    // A row that went away for good ends its rename.
    harness.list.rename(7, "Notes");
    harness.list.retain(|id| id != 7);
    assert_eq!(harness.list.renaming(), None);
}

#[test]
fn dots_lie_in_a_column_before_the_rows() {
    let style = crate::test_styles().list;
    let mut harness = Harness::new(ListOptions::TREE);
    harness.items[1] = harness.items[1].with_dot(true);
    harness.frame();
    let without = harness.scene.rect_count();
    // Without a column for them, dots do not show; with one, the row's dot does.
    harness.options.dots = true;
    harness.frame();
    assert_eq!(harness.scene.rect_count(), without + 1);
    // The rows' content moves past the column: the fold arrows with it.
    let shifted = harness.arrow(0, 0) + Vec2::new(style.dot_slot, 0.0);
    harness.input.pointer_moved(shifted);
    harness.frame();
    harness.input.primary_button(true, shifted);
    harness.frame();
    assert!(harness.list.is_folded(1));
}

#[test]
fn a_found_row_lies_on_the_search_s_colors_at_rest_selected_and_active() {
    // Regression test (#360): a selected row among the found ones looked like the others.
    let mut harness = Harness::new(ListOptions::TREE);
    let found = harness.styles.list.found;
    assert_ne!(found.background, found.selected);
    assert_ne!(found.selected, found.active);
    let drawn = |harness: &Harness, color: Color| {
        harness.scene.rect_fills().any(|fill| {
            let wanted = color.premultiplied();
            fill.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-6)
        })
    };
    // Neither selected nor under the pointer, a found row has a background of its own.
    harness.frame();
    let plain = harness.scene.rect_count();
    harness.items[1] = harness.items[1].with_found(true);
    harness.frame();
    assert_eq!(harness.scene.rect_count(), plain + 1);
    assert!(drawn(&harness, found.background));
    // Selected, its one background is the search's selected color.
    harness.list.set_selected(2, true);
    harness.frame();
    assert_eq!(harness.scene.rect_count(), plain + 1);
    assert!(drawn(&harness, found.selected));
    assert!(!drawn(&harness, found.background));
    // Active, the search's active one.
    harness.list.set_active(Some(2));
    harness.frame();
    assert!(drawn(&harness, found.active));
    assert!(!drawn(&harness, found.selected));
}
