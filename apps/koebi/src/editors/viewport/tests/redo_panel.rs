//! The redo panel over a viewport (#477): its fields take the pointer before the canvas, each
//! change does the last transform again in its step, and it stays until another step comes.

use koebi_core::Vec2;
use koebi_core::input::{Key, MouseButton};
use koebi_doc::NodeId;
use koebi_doc::session::Owner;
use koebi_geom::{Point, Vector};
use koebi_ui::{TEXT_CONFIRM, WidgetId};

use super::edit_mode::select;
use super::{Harness, Offscreen, click_at, drag_to, local_of, with_a_selected_rectangle};
use crate::transform::Change;

/// The middle of the panel's field `index`.
pub(super) fn field(harness: &Harness, index: u64) -> Vec2 {
    let id = WidgetId::new("viewport").with(2).with(index);
    let rect = harness.state.widget_rect(id);
    rect.expect("the redo panel's field").center()
}

/// Clicks the panel's field `index`, types `text` and confirms it.
pub(super) fn type_in(harness: &mut Harness, index: u64, text: &str) {
    let at = field(harness, index);
    click_at(harness, at, MouseButton::Left);
    harness.input.typed(text);
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    harness.frame();
}

/// The change the panel shows, while it shows.
fn shown(harness: &Harness) -> Option<Change> {
    harness.view.redo.last().map(|done| done.change)
}

/// The names of the steps to undo.
fn steps(harness: &Harness) -> Vec<&str> {
    harness.session.document().undo_labels().collect()
}

/// The selected rectangle moved by (12, 5) with G: the panel shows it.
fn moved() -> (Harness, NodeId, Vector) {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    let start = local_of(&harness, rectangle).location;
    harness.move_to(harness.area().center());
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    harness.input.typed("12");
    harness.frame();
    harness.press(Key::Tab);
    harness.frame();
    harness.input.typed("5");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    harness.frame();
    let by = Vector::new(12.0, 5.0);
    assert_eq!(shown(&harness), Some(Change::Move(by)));
    assert_eq!(local_of(&harness, rectangle).location, start + by);
    (harness, rectangle, start)
}

#[test]
fn a_field_dragged_over_an_object_changes_the_field_and_not_the_object() {
    let name = "a_field_dragged_over_an_object_changes_the_field_and_not_the_object";
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, rectangle, start) = moved();
    // The canvas finds objects in what it drew: the rectangle comes under the first field.
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    let at = field(&harness, 0);
    let under = harness.view.to_document(harness.area(), at);
    let location = local_of(&harness, rectangle).location;
    harness.view.camera.center += location - (under - Point::ORIGIN);
    offscreen.settled(&mut harness);
    harness.move_to(at);
    offscreen.render(&mut harness);
    harness.button(MouseButton::Left, true);
    offscreen.render(&mut harness);
    for step in 1..=8_u8 {
        harness.move_to(at + Vec2::new(5.0 * f32::from(step), 0.0));
        offscreen.render(&mut harness);
    }
    harness.button(MouseButton::Left, false);
    offscreen.render(&mut harness);
    harness.frame();
    assert_eq!(steps(&harness), ["Move"]);
    let Some(Change::Move(by)) = shown(&harness) else {
        panic!("the panel went");
    };
    assert!(by.x > 12.0, "{by:?}");
    assert_eq!(by.y, 5.0);
    let location = local_of(&harness, rectangle).location;
    assert!((location - start - by).length() < 1e-9, "{location:?}");
    // A value typed after it applies too: the click in the field picks nothing on the canvas.
    harness.move_to(field(&harness, 1));
    offscreen.render(&mut harness);
    for down in [true, false] {
        harness.button(MouseButton::Left, down);
        offscreen.render(&mut harness);
    }
    harness.input.typed("30");
    offscreen.render(&mut harness);
    harness.input.trigger(&TEXT_CONFIRM);
    offscreen.render(&mut harness);
    let by = Vector::new(by.x, 30.0);
    assert_eq!(shown(&harness), Some(Change::Move(by)));
    let location = local_of(&harness, rectangle).location;
    assert!((location - start - by).length() < 1e-9, "{location:?}");
    assert_eq!(steps(&harness), ["Move"]);
    gpu.assert_no_validation_errors();
}

#[test]
fn successive_changes_all_apply_to_the_same_step() {
    let (mut harness, rectangle, start) = moved();
    for (index, text, by) in [
        (0, "20", Vector::new(20.0, 5.0)),
        (1, "30", Vector::new(20.0, 30.0)),
        (0, "-7", Vector::new(-7.0, 30.0)),
    ] {
        type_in(&mut harness, index, text);
        assert_eq!(shown(&harness), Some(Change::Move(by)));
        let location = local_of(&harness, rectangle).location;
        assert!((location - start - by).length() < 1e-9, "{location:?}");
        assert_eq!(steps(&harness), ["Move"]);
    }
}

#[test]
fn a_cancelled_transform_keeps_the_panel() {
    let (mut harness, rectangle, start) = moved();
    harness.move_to(harness.area().center());
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    harness.move_to(harness.area().center() + Vec2::new(30.0, 10.0));
    harness.frame();
    harness.press(Key::Escape);
    harness.frame();
    harness.frame();
    let by = Vector::new(12.0, 5.0);
    assert_eq!(shown(&harness), Some(Change::Move(by)));
    // And it still adjusts the move.
    type_in(&mut harness, 0, "20");
    let by = Vector::new(20.0, 5.0);
    assert_eq!(shown(&harness), Some(Change::Move(by)));
    assert_eq!(local_of(&harness, rectangle).location, start + by);
    assert_eq!(steps(&harness), ["Move"]);
}

#[test]
fn the_panel_goes_once_deselected_or_undone_and_leaves_the_canvas() {
    let (mut harness, ..) = moved();
    let at = field(&harness, 0);
    select(&mut harness, &[]);
    harness.frame();
    assert_eq!(shown(&harness), None);
    // What it covered is the canvas's again.
    assert!(!harness.view.redo.covered().contains(at));

    let (mut harness, ..) = moved();
    harness.session.undo().unwrap();
    harness.frame();
    assert_eq!(shown(&harness), None);
}

#[test]
fn the_panel_leaves_the_canvas_to_a_gesture_in_progress_and_comes_back_once_cancelled() {
    let (mut harness, ..) = moved();
    let at = field(&harness, 0);
    assert!(harness.view.redo.covered().contains(at));
    // As a curve holds between two clicks of the pen: nothing could be adjusted meanwhile.
    let owner = Owner(9);
    harness.session.begin(owner, "Draw").unwrap();
    harness.frame();
    assert!(harness.view.redo.covered().is_empty());
    assert!(harness.session.cancel(owner));
    harness.frame();
    assert!(harness.view.redo.covered().contains(at));
}

#[test]
fn a_press_on_the_panel_s_title_leaves_a_page_s_name_under_it() {
    let (mut harness, ..) = moved();
    let page = koebi_doc::ops::pages(harness.session.document()).next();
    let page = page.expect("a page");
    let covered = harness.view.redo.covered();
    let title = Vec2::new(covered.center().x, covered.min.y + 12.0);
    let name = harness.view.pages.name(page).expect("a name").center();
    let area = harness.area();
    let by = harness.view.to_document(area, name) - harness.view.to_document(area, title);
    harness.view.camera.center += by;
    harness.frame();
    let name = harness.view.pages.name(page).expect("a name");
    assert!(name.contains(title));
    // Dragged by its name, the page would move.
    drag_to(&mut harness, title, title + Vec2::new(60.0, -40.0), 4);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(steps(&harness), ["Move"]);
    assert!(shown(&harness).is_some());
}

#[test]
fn another_document_puts_the_panel_away_whatever_its_last_step() {
    let (mut harness, ..) = moved();
    let last = harness.session.document().last_step();
    let (other, _) = with_a_selected_rectangle();
    harness.session = other.session;
    let page = koebi_doc::ops::pages(harness.session.document()).next();
    let page = page.expect("a page");
    let mut names = 0;
    while harness.session.document().last_step() < last {
        names += 1;
        let document = harness.session.document_mut().expect("no gesture runs");
        koebi_doc::ops::rename(document, page, &format!("Sheet {names}")).unwrap();
    }
    assert_eq!(harness.session.document().last_step(), last);
    harness.generation += 1;
    harness.frame();
    assert_eq!(shown(&harness), None);
}
