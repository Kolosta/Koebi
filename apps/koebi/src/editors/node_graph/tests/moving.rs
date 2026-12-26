//! Moving the Node Graph's nodes (#405), through the application's keymap: a drag from a node
//! and G, each one undo step that Escape or the right button puts back; a move ended by another
//! document or elsewhere.

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_geom::Point;
use koebi_workspace::EditorId;

use super::super::owner;
use super::detail::fill_of;
use super::routed::{MOTION, assert_near};
use super::{Harness, document};

#[test]
fn dragging_a_node_moves_the_selection_as_one_undo_step() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::new(document);
    harness.click_on(harness.header(number));
    harness.shift_click_on(harness.header(rectangle));
    let (first, second) = (harness.laid(number), harness.laid(rectangle));
    let steps = harness.steps().len();
    // What the press grabbed stays under the pointer, the other selected node as far.
    let from = harness.header(number);
    harness.drag_to(from, from + MOTION);
    assert!(harness.view.selecting.is_dragging());
    let motion = harness.graph_motion(MOTION);
    let moved = |point: Point| Point::new(point.x + motion.x, point.y + motion.y);
    assert_near(harness.placed(number), moved(first));
    assert_near(harness.placed(rectangle), moved(second));
    assert!((harness.laid(number) - moved(first)).length() < 1e-3);
    harness.button(MouseButton::Left, false);
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(harness.session.owner(), None);
    // One step, the selection kept; undone, the nodes lie where the layout puts them.
    let labels = harness.steps();
    assert_eq!(labels.len(), steps + 1);
    assert_eq!(labels.last().map(String::as_str), Some("Move Nodes"));
    assert_eq!(harness.selection().nodes(), [rectangle, number]);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.placed(number), None);
    assert_eq!(harness.placed(rectangle), None);
    assert_eq!(harness.session.redo(), Ok(true));
    harness.frame();
    // A node not selected: selected alone first, in the same step.
    harness.click_on(harness.nowhere(0));
    let steps = harness.steps().len();
    let fill = fill_of(harness.session.document(), rectangle);
    let began = harness.laid(fill);
    let from = harness.header(fill);
    harness.drag_to(from, from - MOTION);
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.selection().nodes(), [fill]);
    assert_near(
        harness.placed(fill),
        Point::new(began.x - motion.x, began.y - motion.y),
    );
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.placed(fill), None);
}

#[test]
fn g_moves_the_selection_until_a_click_escape_or_the_right_button_puts_it_back() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    harness.click_on(harness.header(number));
    let began = harness.laid(number);
    let steps = harness.steps().len();
    let start = harness.nowhere(0);
    let motion = harness.graph_motion(MOTION);
    for is_escape in [true, false] {
        harness.move_to(start);
        harness.press(Key::G);
        assert!(harness.view.selecting.is_dragging());
        harness.move_to(start + MOTION);
        assert_near(
            harness.placed(number),
            Point::new(began.x + motion.x, began.y + motion.y),
        );
        // Escape, or the right button.
        if is_escape {
            harness.press(Key::Escape);
        } else {
            harness.button(MouseButton::Right, true);
            harness.button(MouseButton::Right, false);
        }
        assert!(!harness.view.selecting.is_dragging());
        assert_eq!(harness.placed(number), None);
        assert_eq!(harness.steps().len(), steps);
        assert_eq!(harness.session.owner(), None);
    }
    // Shift slows it to a tenth; a click over nothing keeps the move, and only that.
    harness.move_to(start);
    harness.press(Key::G);
    harness.move_to(start + MOTION);
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.move_to(start + MOTION * 2.0);
    harness.hold(Modifiers::NONE);
    let slowed = Point::new(began.x + motion.x * 1.1, began.y + motion.y * 1.1);
    assert_near(harness.placed(number), slowed);
    assert_eq!(harness.node_under(harness.pointer), None);
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(
        harness.steps().last().map(String::as_str),
        Some("Move Nodes")
    );
    assert_eq!(harness.selection().nodes(), [number]);
    assert_near(harness.placed(number), slowed);
}

#[test]
fn escape_puts_a_drag_back_and_enter_keeps_a_move() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let steps = harness.steps().len();
    // Escape while the button is down: the node back and deselected again, no step; the
    // release then does nothing more.
    let from = harness.header(number);
    harness.drag_to(from, from + MOTION);
    assert!(harness.placed(number).is_some());
    harness.press(Key::Escape);
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(harness.placed(number), None);
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.placed(number), None);
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.session.owner(), None);
    assert_eq!(harness.steps().len(), steps);
    // Enter keeps a move.
    harness.click_on(harness.header(number));
    let began = harness.laid(number);
    let start = harness.nowhere(0);
    harness.move_to(start);
    harness.press(Key::G);
    harness.move_to(start + MOTION);
    harness.press(Key::Enter);
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(
        harness.steps().last().map(String::as_str),
        Some("Move Nodes")
    );
    let motion = harness.graph_motion(MOTION);
    let moved = Point::new(began.x + motion.x, began.y + motion.y);
    assert_near(harness.placed(number), moved);
}

#[test]
fn a_move_ends_with_another_document_or_its_gesture_ended_elsewhere() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let owner = owner(EditorId::from_saved(5));
    // Another document while a drag moves a node: everything back, the move over.
    let from = harness.header(number);
    harness.drag_to(from, from + MOTION);
    assert_eq!(harness.session.owner(), Some(owner));
    harness.generation += 1;
    harness.frame();
    assert!(!harness.view.selecting.is_dragging());
    assert_eq!(harness.session.owner(), None);
    assert_eq!(harness.placed(number), None);
    harness.button(MouseButton::Left, false);
    // G, its gesture ended elsewhere (the editor closed, showing another kind, a copy of its
    // view): nothing follows the pointer any more, which is free again.
    harness.click_on(harness.header(number));
    harness.press(Key::G);
    assert!(harness.view.selecting.move_cursor().is_some());
    assert!(harness.session.cancel(owner));
    harness.frame();
    assert!(!harness.view.selecting.is_dragging());
    assert!(harness.view.selecting.move_cursor().is_none());
    harness.frame();
    assert!(!harness.state.is_action_in_progress());
}
