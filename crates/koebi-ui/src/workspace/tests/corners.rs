//! Tests of corner drags: splitting an area along the drag, joining a neighbour, the arrow that
//! shows where the area grows, and Escape.

use super::*;

/// Inside the bottom-left corner of the left panel, (4, 4) to (400, 600).
const LEFT_BOTTOM_CORNER: Vec2 = Vec2::new(8.0, 596.0);
/// Inside the top-right corner of the left panel, at the top of the bar.
const LEFT_TOP_RIGHT_CORNER: Vec2 = Vec2::new(396.0, 6.0);

#[test]
fn dragging_a_corner_inwards_splits_along_the_drag() {
    let mut harness = Harness::halves();
    harness.input.pointer_moved(LEFT_BOTTOM_CORNER);
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::CornerBottomLeft);
    // A horizontal drag makes a vertical line where the pointer lets go.
    harness.drag(LEFT_BOTTOM_CORNER, Vec2::new(202.0, 560.0));
    assert_eq!(harness.areas().len(), 3);
    assert!(
        close(harness.left().x1, GRID / 4, 2),
        "{:?}",
        harness.left()
    );
    assert_eq!(harness.host.copied.len(), 1);
    assert!(!harness.view.is_operating());
    harness.workspace.check().unwrap();
    // A vertical drag makes a horizontal line.
    harness.drag(LEFT_BOTTOM_CORNER, Vec2::new(20.0, 302.0));
    assert_eq!(harness.areas().len(), 4);
    assert!(
        close(harness.left().y1, GRID / 2, 2),
        "{:?}",
        harness.left()
    );
}

#[test]
fn dragging_a_corner_into_a_neighbour_joins_it() {
    let mut harness = Harness::halves();
    let ids = harness.area_ids();
    let right_editor = harness.workspace.stack(ids[1]).unwrap().active();
    harness.drag(LEFT_TOP_RIGHT_CORNER, Vec2::new(600.0, 300.0));
    assert_eq!(harness.areas(), [GridRect::FULL]);
    assert_eq!(harness.host.removed, [right_editor]);
}

#[test]
fn escape_cancels_a_corner_drag() {
    let mut harness = Harness::halves();
    let before = harness.areas();
    harness.input.pointer_moved(LEFT_BOTTOM_CORNER);
    harness.frame();
    harness.input.primary_button(true, LEFT_BOTTOM_CORNER);
    harness.frame();
    harness.input.pointer_moved(Vec2::new(202.0, 560.0));
    harness.frame();
    assert!(harness.view.is_operating());
    assert_eq!(harness.state.cursor(), CursorShape::SplitVertical);
    harness.input.trigger(&OPERATION_CANCEL);
    harness.frame();
    harness.input.primary_button(false, Vec2::new(202.0, 560.0));
    harness.frame();
    assert_eq!(harness.areas(), before);
    assert_eq!(harness.host.copied, []);
}

/// Moves the pointer to `to` with the button held since `from`, and lays out a frame.
fn hold_at(harness: &mut Harness, from: Vec2, to: Vec2) {
    harness.input.pointer_moved(from);
    harness.frame();
    harness.input.primary_button(true, from);
    harness.frame();
    harness.input.pointer_moved((from + to) * 0.5);
    harness.frame();
    harness.input.pointer_moved(to);
    harness.frame();
    harness.frame();
}

#[test]
fn corner_drags_point_where_the_area_grows_and_refuse_elsewhere() {
    // #99: three columns; a drag from the left column's corner.
    let (third, two_thirds) = (GRID / 3, 2 * (GRID / 3));
    let mut harness = Harness::tiled(&[
        (0, GridRect::new(0, 0, third, GRID)),
        (1, GridRect::new(third, 0, two_thirds, GRID)),
        (2, GridRect::new(two_thirds, 0, GRID, GRID)),
    ]);
    // The top-right corner of the left column, within the top bar's padding.
    let corner = Vec2::new(2.0 + 800.0 / 3.0 - 6.0, 6.0);
    // Into the middle column: the left one grows right.
    hold_at(&mut harness, corner, Vec2::new(400.0, 300.0));
    assert_eq!(harness.state.cursor(), CursorShape::ArrowRight);
    // Over the right column, not adjacent: nothing can happen there.
    harness.input.pointer_moved(Vec2::new(700.0, 300.0));
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::NotAllowed);
    // Outside every area as well.
    harness.input.pointer_moved(Vec2::new(1.0, 300.0));
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.cursor(), CursorShape::NotAllowed);
    harness.input.primary_button(false, Vec2::new(1.0, 300.0));
    harness.frame();
    assert_eq!(harness.areas().len(), 3);
}

#[test]
fn a_corner_drag_joins_areas_that_only_partly_share_an_edge() {
    // #98: A (top left, two thirds high) and D (bottom right, two thirds high) share the
    // middle third of the line between the columns.
    let (third, two_thirds) = (GRID / 3, 2 * (GRID / 3));
    let mut harness = Harness::tiled(&[
        (0, GridRect::new(0, 0, GRID / 2, two_thirds)),
        (1, GridRect::new(0, two_thirds, GRID / 2, GRID)),
        (2, GridRect::new(GRID / 2, 0, GRID, third)),
        (3, GridRect::new(GRID / 2, third, GRID, GRID)),
    ]);
    // A's bottom-right corner, into D.
    let corner = Vec2::new(396.0, 2.0 + 400.0 - 6.0);
    hold_at(&mut harness, corner, Vec2::new(600.0, 350.0));
    assert_eq!(harness.state.cursor(), CursorShape::ArrowRight);
    // The preview darkens both leftovers: four translucent pieces and an outline at least.
    let preview = harness.frame();
    assert!(preview.rect_count() >= 5);
    harness.input.primary_button(false, Vec2::new(600.0, 350.0));
    harness.frame();
    assert_eq!(
        harness.areas(),
        [
            GridRect::new(0, third, GRID, two_thirds),
            GridRect::new(0, two_thirds, GRID, GRID),
            GridRect::new(0, 0, GRID, third),
        ]
    );
    assert_eq!(harness.host.removed, [EditorId::from_saved(3)]);
    harness.workspace.check().unwrap();
}
