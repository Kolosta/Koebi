//! Tests of the gutters: dragging a line between areas, its limits, Shift and Ctrl, Escape,
//! and the band shown along it.

use super::*;

#[test]
fn dragging_a_gutter_moves_its_line_and_escape_restores_it() {
    let mut harness = Harness::halves();
    let before = harness.areas();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    assert!(harness.view.is_operating());
    // 80 pixels right is a tenth of the grid.
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(80.0, 0.0));
    harness.frame();
    assert!(
        close(harness.left().x1, GRID / 2 + GRID / 10, 2),
        "{:?}",
        harness.left()
    );
    // The resize cursor stays during the drag.
    assert_eq!(harness.state.cursor(), CursorShape::ResizeHorizontal);
    harness.input.trigger(&OPERATION_CANCEL);
    harness.frame();
    assert_eq!(harness.areas(), before);
    assert!(!harness.view.is_operating());
    // Moving on after the cancel changes nothing.
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(160.0, 0.0));
    harness.frame();
    harness
        .input
        .primary_button(false, GUTTER_AT + Vec2::new(160.0, 0.0));
    harness.frame();
    assert_eq!(harness.areas(), before);
}

/// Where the left half's content ends for the left area's right edge at `x1`, in pixels: the
/// grid spans 800 pixels from 2, and half a gap lies between the line and each panel.
fn left_content_end(harness: &Harness) -> f32 {
    #[allow(
        clippy::cast_precision_loss,
        reason = "grid positions are far below f32's exact range"
    )]
    let line = 2.0 + harness.left().x1 as f32 / GRID as f32 * 800.0;
    line - harness.styles.workspace.gap * 0.5
}

/// Asserts that the left editor, drawn last, ends half a gap before the left area's line.
fn assert_left_content_at_the_line(harness: &Harness, when: &str) {
    let (_, left) = harness.host.drawn[0];
    let end = left_content_end(harness);
    assert!(
        (left.max.x - end).abs() < 0.5,
        "{when}: {left:?} ends away from the line at {end}"
    );
}

#[test]
fn editors_follow_the_line_in_the_frame_it_moves() {
    // #496: the editors were laid out before the gutter moved the line, a frame behind it.
    let mut harness = Harness::halves();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    for step in 1..=3_u8 {
        harness.host.drawn.clear();
        harness
            .input
            .pointer_moved(GUTTER_AT + Vec2::new(40.0 * f32::from(step), 0.0));
        harness.frame();
        // The editors were laid out at the line the band is drawn on in this very frame.
        assert_left_content_at_the_line(&harness, &format!("step {step}"));
    }
    // A release carrying a last movement: the editors end where the line does.
    harness.host.drawn.clear();
    harness
        .input
        .primary_button(false, GUTTER_AT + Vec2::new(160.0, 0.0));
    harness.frame();
    assert!(!harness.view.is_operating());
    assert!(close(harness.left().x1, GRID / 2 + GRID / 5, 2));
    assert_left_content_at_the_line(&harness, "release");
}

#[test]
fn escape_draws_the_editors_at_the_restored_line_at_once() {
    // #496: the frame that cancels a resize lays the editors out at the line it restores.
    let mut harness = Harness::halves();
    let before = harness.areas();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(80.0, 0.0));
    harness.frame();
    harness.host.drawn.clear();
    harness.input.trigger(&OPERATION_CANCEL);
    harness.frame();
    assert_eq!(harness.areas(), before);
    assert_left_content_at_the_line(&harness, "cancel");
}

#[test]
fn a_press_the_workspace_lost_ends_the_resize_where_it_is() {
    // #496: a frame drawn without the workspace frees its gutter; the line must not follow the
    // pointer afterwards, button up or not.
    let mut harness = Harness::halves();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(80.0, 0.0));
    harness.frame();
    let moved = harness.areas();
    {
        let mut scene = Scene::new();
        let _ui = Ui::new(
            &mut scene,
            &harness.styles,
            &harness.input,
            &mut harness.state,
        );
    }
    harness.input.end_frame();
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(160.0, 0.0));
    harness.frame();
    assert_eq!(harness.areas(), moved);
    assert!(!harness.view.is_operating());
    harness
        .input
        .primary_button(false, GUTTER_AT + Vec2::new(240.0, 0.0));
    harness.frame();
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(320.0, 0.0));
    harness.frame();
    assert_eq!(harness.areas(), moved);
}

#[test]
fn dragging_a_gutter_allocates_nothing_in_steady_frames() {
    // #496: a drag frame allocated 18 times (the layout copied, the line's runs collected, each
    // title laid out again at every width).
    let mut harness = Harness::halves();
    let mut scene = Scene::new();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame_into(&mut scene);
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame_into(&mut scene);
    let mut x = GUTTER_AT.x;
    let mut step = |harness: &mut Harness, scene: &mut Scene| {
        x += 3.0;
        harness.host.drawn.clear();
        harness.input.pointer_moved(Vec2::new(x, GUTTER_AT.y));
        harness.frame_into(scene);
    };
    for _ in 0..4 {
        step(&mut harness, &mut scene);
    }
    let (count, ()) = koebi_testkit::allocations(|| step(&mut harness, &mut scene));
    assert!(harness.view.is_operating());
    assert_eq!(count, 0, "a frame of a gutter drag allocated");
}

#[test]
fn releasing_keeps_the_resize() {
    let mut harness = Harness::halves();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    harness
        .input
        .primary_button(false, GUTTER_AT - Vec2::new(80.0, 0.0));
    harness.frame();
    assert!(close(harness.left().x1, GRID / 2 - GRID / 10, 2));
    assert!(!harness.view.is_operating());
    harness.workspace.check().unwrap();
}

#[test]
fn shift_resizes_ten_times_finer_and_ctrl_snaps() {
    let mut harness = Harness::halves();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    harness.input.set_modifiers(Modifiers::LEFT_SHIFT);
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(80.0, 0.0));
    harness.frame();
    assert!(
        close(harness.left().x1, GRID / 2 + GRID / 100, 2),
        "{:?}",
        harness.left()
    );
    // Releasing Shift mid-drag: later moves are full speed, earlier ones stay fine.
    harness.input.set_modifiers(Modifiers::default());
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(160.0, 0.0));
    harness.frame();
    assert!(close(
        harness.left().x1,
        GRID / 2 + GRID / 100 + GRID / 10,
        3
    ));
    // Ctrl snaps to a 48th of the window.
    harness.input.set_modifiers(Modifiers::LEFT_CTRL);
    harness
        .input
        .pointer_moved(GUTTER_AT + Vec2::new(163.0, 0.0));
    harness.frame();
    let steps = f64::from(harness.left().x1) * 48.0 / f64::from(GRID);
    assert!(
        (steps - steps.round()).abs() * f64::from(GRID) / 48.0 < 1.0,
        "{steps}"
    );
}

#[test]
fn resizing_stops_at_the_minimum_size() {
    let mut harness = Harness::halves();
    harness.input.pointer_moved(GUTTER_AT);
    harness.frame();
    harness.input.primary_button(true, GUTTER_AT);
    harness.frame();
    harness.input.pointer_moved(Vec2::new(-500.0, 300.0));
    harness.frame();
    // 40 pixels of 800, rounded up.
    let min = koebi_workspace::grid_length(harness.styles.workspace.min_size, 800.0);
    assert_eq!(harness.left().x1, min);
    // Coming back moves the line again at once.
    harness.input.pointer_moved(Vec2::new(-420.0, 300.0));
    harness.frame();
    assert!(harness.left().x1 > min);
}

#[test]
fn the_band_shows_after_the_hover_delay() {
    let mut harness = Harness::halves();
    let resting = harness.frame().rect_count();
    harness.input.pointer_moved(GUTTER_AT);
    let hovering = harness.frame().rect_count();
    assert_eq!(hovering, resting);
    let delay = harness.styles.workspace.hover_delay;
    assert_eq!(harness.state.redraw_at(), Some(delay));
    harness.input.set_time(delay);
    // The whole line, then the stretch between the two hovered areas.
    assert_eq!(harness.frame().rect_count(), resting + 2);
    harness.input.pointer_moved(Vec2::new(200.0, 300.0));
    harness.input.set_time(delay * 2);
    assert_eq!(harness.frame().rect_count(), resting);
}
