//! Tests of what lists do for rows that show something of their own (the Outliner): Alt,
//! secondary presses that leave the selection, the row a click reports, renaming, dimmed rows,
//! struck rows, found rows, dots, centering, what folded rows hold.

use super::*;

#[test]
fn while_rows_are_picked_a_click_picks_one_that_may_be_and_nothing_else_changes() {
    let picking = ListOptions {
        picking: true,
        ..ListOptions::TREE
    };
    // Three rows show: the others lie below, to scroll to.
    let mut harness = Harness::with_height(picking, 3.0 * ROW);
    harness.rules.unpickable = vec![2];
    // Under the pointer, a row that may be picked lights; one that may not does not.
    let lit = |harness: &mut Harness, at: Vec2| {
        harness.input.pointer_moved(at);
        harness.frame();
        harness.frame();
        harness.scene.rect_count()
    };
    let away = lit(&mut harness, Vec2::new(150.0, 500.0));
    assert_eq!(lit(&mut harness, Harness::row(1)), away);
    assert_eq!(lit(&mut harness, Harness::row(2)), away + 1);
    assert_eq!(harness.click(Harness::row(1)).picked, None);
    let response = harness.click(Harness::row(2));
    assert_eq!(response.picked, Some(3));
    // Nothing is selected, opened or dragged meanwhile.
    assert!(!response.selection_changed && response.clicked.is_none());
    let again = harness.click(Harness::row(2));
    assert!(again.double_clicked.is_none() && harness.selected().is_empty());
    harness.drag_to(Harness::row(2), Harness::row(0));
    assert!(!harness.list.is_dragging());
    harness.input.primary_button(false, Harness::row(0));
    harness.frame();
    // The rows still scroll and fold.
    harness.input.pointer_moved(Harness::row(1));
    harness.input.scrolled(Vec2::new(0.0, -1.0));
    harness.frame();
    harness.frame();
    assert!(harness.list.scroll().offset().y > 0.0);
    harness.list.scroll().set_offset(Vec2::ZERO);
    harness.frame();
    let arrow = harness.arrow(0, 0);
    harness.click(arrow);
    assert!(harness.list.is_folded(1));
}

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
fn rows_select_on_the_press_unless_it_may_drag_them() {
    let options = ListOptions {
        selection: ListSelection::Single,
        ..ListOptions::LIST
    };
    for drag in [false, true] {
        let mut harness = Harness::new(ListOptions { drag, ..options });
        harness.frame();
        harness.input.primary_button(true, Harness::row(1));
        let pressed = harness.frame().clicked;
        harness.input.primary_button(false, Harness::row(1));
        let released = harness.frame().clicked;
        let expected = if drag {
            (None, Some(2))
        } else {
            (Some(2), None)
        };
        assert_eq!((pressed, released), expected, "drag: {drag}");
    }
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
fn a_struck_row_is_crossed_out_in_its_label_s_color() {
    let mut harness = Harness::new(ListOptions::LIST);
    harness.state.set_fonts(Fonts::with_embedded());
    let label = harness.styles.list.label.premultiplied();
    let lines = |harness: &Harness| {
        harness
            .scene
            .rect_fills()
            .filter(|fill| fill.iter().zip(label).all(|(a, b)| (a - b).abs() < 1e-6))
            .count()
    };
    harness.frame();
    let (plain, inked) = (harness.scene.rect_count(), lines(&harness));
    harness.items[1] = harness.items[1].with_struck(true);
    harness.frame();
    assert_eq!(harness.scene.rect_count(), plain + 1);
    assert_eq!(lines(&harness), inked + 1);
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

#[test]
fn a_folded_row_shows_what_it_holds_in_place_of_how_many_rows_it_hides() {
    let mut harness = Harness::new(ListOptions {
        counts: true,
        ..ListOptions::TREE
    });
    harness.state.set_fonts(Fonts::with_embedded());
    harness.list.set_folded(1, true);
    harness.frame();
    let counted = (
        harness.scene.icon_count(),
        harness.scene.glyph_count(),
        harness.scene.rect_count(),
    );
    harness.rules.summary.add(koebi_icons::objects::FOLDER, 1);
    harness
        .rules
        .summary
        .add_selected(koebi_icons::shapes::RECTANGLE, 3);
    harness.frame();
    // A folder alone, three shapes: "3" in place of "5", on the selected rows' background.
    assert_eq!(harness.scene.icon_count(), counted.0 + 2);
    assert_eq!(harness.scene.glyph_count(), counted.1);
    assert_eq!(harness.scene.rect_count(), counted.2 + 1);
    let selected = harness.styles.list.summary_selected.premultiplied();
    assert!(
        harness
            .scene
            .rect_fills()
            .any(|fill| fill.iter().zip(selected).all(|(a, b)| (a - b).abs() < 1e-6))
    );
    // Unfolded, it shows nothing of what it holds.
    harness.list.set_folded(1, false);
    harness.frame();
    let unfolded = harness.scene.icon_count();
    harness.rules.summary = RowSummary::default();
    harness.frame();
    assert_eq!(harness.scene.icon_count(), unfolded);
}

#[test]
fn a_summary_shows_the_kinds_that_fit_before_the_row_s_end_items() {
    let mut harness = Harness::new(ListOptions::TREE);
    harness.state.set_fonts(Fonts::with_embedded());
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(140.0, 160.0));
    harness.list.set_folded(1, true);
    harness.frame();
    let arrows = harness.scene.icon_count();
    let kinds = [
        koebi_icons::objects::FOLDER,
        koebi_icons::shapes::RECTANGLE,
        koebi_icons::shapes::ELLIPSE,
        koebi_icons::objects::DOCUMENT,
        koebi_icons::curves::BEZIER,
        koebi_icons::curves::FREE,
        koebi_icons::curves::POLY_LINE,
    ];
    for icon in kinds {
        harness.rules.summary.add(icon, 3);
    }
    harness.frame();
    // Some kinds, not all, and none over the toggle at the row's end.
    let shown = harness.scene.icon_count() - arrows;
    assert!((1..kinds.len()).contains(&shown), "{shown} kinds shown");
    let toggle = harness.rules.end - ROW;
    assert!(
        harness
            .scene
            .icon_draws()
            .all(|([x, _, width, _], _)| x + width <= toggle)
    );
}
