//! Mixed fields: a dash without unit or bar, typing from nothing, and every way of setting a
//! value reporting it.

use koebi_core::Vec2;
use koebi_core::expr::MILLIMETER;

use super::*;
use crate::operation::OPERATION_CANCEL;
use crate::widgets::text_field::TEXT_CONFIRM;

/// One frame of a 0..10 field on a bar, mixed or not, in millimeters.
fn show(harness: &mut Harness, value: &mut f64, mixed: bool) -> (NumberFieldResponse, Scene) {
    harness.frame(|ui| {
        NumberField::new(ID, value)
            .label("Size")
            .unit(&MILLIMETER)
            .range(0.0, 10.0)
            .bar(BarMapping::Linear)
            .step_buttons(true)
            .mixed(mixed)
            .show(ui, field())
    })
}

/// Presses and releases the field without a drag, then shows the edit that starts.
fn start_typing(harness: &mut Harness, value: &mut f64) {
    show(harness, value, true);
    harness.input.primary_button(true, field().center());
    show(harness, value, true);
    harness.input.primary_button(false, field().center());
    show(harness, value, true);
    assert!(show(harness, value, true).0.editing);
}

/// The text being typed.
fn typed_text(harness: &Harness) -> &str {
    harness
        .state
        .number
        .edit
        .as_ref()
        .map_or("", |edit| edit.text.as_str())
}

#[test]
fn a_mixed_field_shows_a_dash_without_its_unit_or_its_bar() {
    let mut harness = Harness::new();
    let mut value = 2.5;
    let plain = show(&mut harness, &mut value, false).1;
    // The box and the bar; "Size", "2.50" and " mm", whose space draws nothing.
    assert_eq!((plain.rect_count(), plain.glyph_count()), (2, 4 + 4 + 2));
    let mixed = show(&mut harness, &mut value, true).1;
    // The box alone; "Size" and the dash.
    assert_eq!((mixed.rect_count(), mixed.glyph_count()), (1, 4 + 1));
}

#[test]
fn typing_a_mixed_field_starts_empty_and_keeping_nothing_changes_nothing() {
    let mut harness = Harness::new();
    let mut value = 2.0;
    start_typing(&mut harness, &mut value);
    assert_eq!(typed_text(&harness), "");
    // Enter on nothing ends the edit, leaving the values: not an invalid expression.
    harness.input.trigger(&TEXT_CONFIRM);
    let kept = show(&mut harness, &mut value, true).0;
    assert_eq!(kept.ended, Some(EditEnd::Cancelled));
    assert!(!kept.changed && !kept.editing && close(value, 2.0));
}

#[test]
fn a_value_typed_in_a_mixed_field_is_reported_even_when_it_is_the_one_given() {
    let mut harness = Harness::new();
    let mut value = 2.0;
    start_typing(&mut harness, &mut value);
    harness.input.typed("2");
    show(&mut harness, &mut value, true);
    harness.input.trigger(&TEXT_CONFIRM);
    let typed = show(&mut harness, &mut value, true).0;
    assert_eq!(typed.ended, Some(EditEnd::Confirmed));
    assert!(typed.changed && close(value, 2.0));
}

#[test]
fn a_step_from_a_mixed_field_is_reported_even_at_a_bound() {
    let mut harness = Harness::new();
    let mut value = 10.0;
    let side = harness.styles.number_field.step_width;
    let right = Vec2::new(field().max.x - side * 0.5, field().center().y);
    show(&mut harness, &mut value, true);
    harness.input.primary_button(true, right);
    harness.input.primary_button(false, right);
    let stepped = show(&mut harness, &mut value, true).0;
    // Kept at the bound, and given to all.
    assert!(stepped.changed && close(value, 10.0));
    // Not mixed, the same step at the bound changes nothing.
    harness.input.primary_button(true, right);
    harness.input.primary_button(false, right);
    assert!(!show(&mut harness, &mut value, false).0.changed);
}

#[test]
fn a_drag_gives_its_value_to_all_and_a_cancel_restores_the_one_given() {
    let mut harness = Harness::new();
    let mut value = 4.0;
    let unbounded = |harness: &mut Harness, value: &mut f64, mixed: bool| {
        harness
            .frame(|ui| NumberField::new(ID, value).mixed(mixed).show(ui, field()))
            .0
    };
    unbounded(&mut harness, &mut value, true);
    harness.input.primary_button(true, field().center());
    unbounded(&mut harness, &mut value, true);
    // Past the threshold across the field: dragging, without travel along it.
    let threshold = harness.styles.input.drag_threshold;
    harness.input.pointer_moved_by(Vec2::new(0.0, threshold));
    let dragged = unbounded(&mut harness, &mut value, true);
    // At the value given, and reported, so that all take it.
    assert!(
        dragged.dragging && dragged.changed && close(value, 4.0),
        "{value}"
    );
    // The caller gave it to all: the field is no longer mixed. Further, then cancelled.
    let two = harness.steps(2.0);
    harness.input.pointer_moved_by(two);
    unbounded(&mut harness, &mut value, false);
    assert!(close(value, 4.2), "{value}");
    harness.input.trigger(&OPERATION_CANCEL);
    let cancelled = unbounded(&mut harness, &mut value, false);
    assert_eq!(cancelled.ended, Some(EditEnd::Cancelled));
    assert!(cancelled.changed && close(value, 4.0), "{value}");
}

#[test]
fn a_drag_cancelled_before_the_threshold_leaves_a_mixed_field_mixed() {
    let mut harness = Harness::new();
    let mut value = 4.0;
    show(&mut harness, &mut value, true);
    harness.input.primary_button(true, field().center());
    show(&mut harness, &mut value, true);
    harness.input.trigger(&OPERATION_CANCEL);
    let cancelled = show(&mut harness, &mut value, true).0;
    assert_eq!(cancelled.ended, Some(EditEnd::Cancelled));
    assert!(!cancelled.changed && close(value, 4.0));
}
