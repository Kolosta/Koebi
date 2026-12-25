//! The eyedropper over a viewport (ADR 0032): a click picks the object the canvas shows under
//! it for the row that asked, selecting nothing; an object that may not stand leaves the
//! session going; the canvas still zooms; Escape gives up.

use super::*;

/// Clicks at `at` and lets the canvas answer, as the window renders the frame that asked.
fn click_answered(harness: &mut Harness, offscreen: &mut Offscreen<'_>, at: Vec2) {
    harness.move_to(at);
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    offscreen.render(harness);
    harness.frame();
}

#[test]
fn a_click_picks_the_object_under_the_pointer_for_the_eyedropper_selecting_nothing() {
    let name = "a_click_picks_the_object_under_the_pointer_for_the_eyedropper_selecting_nothing";
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let mut harness = Harness::sized(Vec2::new(480.0, 320.0));
    let (mut document, page) = koebi_doc::ops::new_document().unwrap();
    let rectangle = koebi_doc::ops::add_shape(
        &mut document,
        page.stack,
        koebi_doc::ops::Shape::Rectangle(Vector::new(120.0, 80.0)),
    )
    .unwrap();
    document.reset_history();
    harness.session = Session::new(document);
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    let program = std::sync::Arc::clone(&evaluator.programs(harness.session.document())[0]);
    offscreen.pages = vec![std::sync::Arc::clone(&program)];
    offscreen.render(&mut harness);
    offscreen.render(&mut harness);
    let bounds = drawn_bounds(&program, rectangle);
    let inside = Point::new(bounds.max.x - 10.0, bounds.max.y - 10.0);
    let at = harness.view.to_screen_f32(harness.area(), inside);
    // A session in which the rectangle may not stand: the click picks nothing.
    let asker = harness.picking.asker(WidgetId::new("row"), rectangle);
    harness.picking.start(asker, &[]);
    harness.frame();
    click_answered(&mut harness, &mut offscreen, at);
    assert!(harness.picking.is_picking(), "the session goes on");
    assert_eq!(harness.picking.take(asker), None);
    // Meanwhile the wheel zooms, as it does outside a session, about the pointer.
    let zoom = harness.view.camera.zoom;
    harness.wheel(Vec2::new(0.0, 1.0));
    harness.frame();
    assert!(
        harness.view.camera.zoom > zoom,
        "the canvas zooms during a session"
    );
    assert!(harness.picking.is_picking());
    harness.wheel(Vec2::new(0.0, -1.0));
    harness.frame();
    let at = harness.view.to_screen_f32(harness.area(), inside);
    // One in which it may: the click picks it, for the row, and selects nothing.
    harness.picking.start(asker, &[rectangle]);
    harness.frame();
    click_answered(&mut harness, &mut offscreen, at);
    assert!(!harness.picking.is_picking());
    assert_eq!(harness.picking.take(asker), Some(rectangle));
    assert_eq!(harness.session.selection().objects(), []);
    assert_eq!(harness.session.document().undo_labels().count(), 0);
    // The session over, a click selects as it did.
    click_answered(&mut harness, &mut offscreen, at);
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    // Escape gives up.
    harness.picking.start(asker, &[rectangle]);
    harness.frame();
    harness.key(Key::Escape, true);
    harness.key(Key::Escape, false);
    harness.frame();
    assert!(!harness.picking.is_picking());
    gpu.assert_no_validation_errors();
}
