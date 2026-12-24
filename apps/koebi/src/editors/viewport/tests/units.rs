//! Lengths in the unit the document is set up in, over a viewport (#380, part 5): values typed
//! during a move count in it, the redo panel shows and edits them in it, and so does a custom
//! page size; a field not edited keeps its length exactly.

use koebi_core::Vec2;
use koebi_core::input::{Key, MouseButton};
use koebi_doc::{Setup, UnitSystem, ops};
use koebi_geom::Vector;
use koebi_ui::{TEXT_CONFIRM, WidgetId};

use super::{
    Harness, click_at, local_of, page_menu, program_of, with_a_selected_rectangle, with_two_pages,
};
use crate::transform::Change;

/// Sets `harness`'s document up in `units`.
fn set_up_in(harness: &mut Harness, units: UnitSystem) {
    let document = harness.session.document_mut().expect("no gesture runs");
    let setup = Setup {
        units,
        ..Setup::default()
    };
    ops::set_setup(document, setup).unwrap();
    harness.frame();
}

/// Clicks the redo panel's field `index`, types `text` and confirms it.
fn type_in_redo(harness: &mut Harness, index: u64, text: &str) {
    let id = WidgetId::new("viewport").with(2).with(index);
    let field = harness
        .state
        .widget_rect(id)
        .expect("the redo panel's field");
    click_at(harness, field.center(), MouseButton::Left);
    harness.input.typed(text);
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
}

#[test]
fn a_move_typed_and_redone_counts_in_the_document_s_unit() {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    set_up_in(&mut harness, UnitSystem::Imperial);
    let before = local_of(&harness, rectangle).location;
    harness.move_to(harness.area().center());
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    // A bare number counts in inches, a number with its unit in that unit.
    harness.input.typed("1");
    harness.frame();
    harness.press(Key::Tab);
    harness.frame();
    harness.input.typed("10mm");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    let moved = local_of(&harness, rectangle).location - before;
    assert!(
        (moved - Vector::new(25.4, 10.0)).length() < 1e-9,
        "{moved:?}"
    );
    // The redo panel shows the move in inches: 2 inches across, the other axis left exactly.
    let (done, _) = harness.view.last.expect("the last transform");
    assert_eq!(done.change, Change::Move(Vector::new(25.4, 10.0)));
    type_in_redo(&mut harness, 0, "2");
    let (done, _) = harness.view.last.expect("the move redone");
    assert_eq!(done.change, Change::Move(Vector::new(50.8, 10.0)));
}

#[test]
fn a_custom_size_in_pixels_changes_only_the_side_typed() {
    let (mut harness, [_, second]) = with_two_pages();
    set_up_in(&mut harness, UnitSystem::Pixel);
    let mut keys = vec![Key::Right];
    keys.extend([Key::Down; 6]);
    page_menu(&mut harness, second, 2, &keys);
    harness.frame();
    let popup = harness
        .view
        .pages
        .custom_size_popup()
        .expect("the popup of a custom size");
    let row = harness.styles.button.height;
    let padding = harness.styles.menu.padding_vertical + harness.styles.menu.border_width;
    let width = Vec2::new(popup.center().x, popup.min.y + padding + row * 0.5);
    click_at(&mut harness, width, MouseButton::Left);
    // 960 pixels, 96 an inch: 10 inches; the height stays 210 mm, not a rounding of it.
    harness.input.typed("960");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(
        program_of(&mut harness, second).size(),
        Vector::new(254.0, 210.0)
    );
}
