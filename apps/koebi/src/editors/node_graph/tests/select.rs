//! Selecting the Node Graph's nodes (#405), through the application's keymap: clicks and
//! Shift+clicks, the objects that follow their nodes in Object mode only, boxes; what fields and
//! another editor's gestures keep; the selection's image and its steady frames.

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Mode, ops};
use koebi_geom::{Point, Vector};

use super::super::NODES;
use super::detail::fill_of;
use super::routed::MOTION;
use super::{Harness, ID, document};
use crate::editors::golden::assert_golden;

#[test]
fn a_click_selects_a_node_alone_its_object_too_and_shift_toggles() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::new(document);
    let objects = harness.selection().objects().to_vec();
    // A node that is not an object's: it alone, the objects as they were.
    harness.click_on(harness.header(number));
    assert_eq!(harness.selection().nodes(), [number]);
    assert_eq!(harness.selection().active_node(), Some(number));
    assert_eq!(harness.selection().objects(), objects);
    assert_eq!(harness.steps().last().map(String::as_str), Some("Select"));
    // An object's node: its object as well, as the Viewport selects it.
    harness.click_on(harness.header(rectangle));
    assert_eq!(harness.selection().nodes(), [rectangle]);
    assert_eq!(harness.selection().objects(), [rectangle]);
    assert_eq!(harness.selection().active(), Some(rectangle));
    // Shift adds a node, active; a click on a selected node makes it active, the others kept.
    harness.shift_click_on(harness.header(number));
    assert_eq!(harness.selection().nodes(), [rectangle, number]);
    assert_eq!(harness.selection().active_node(), Some(number));
    harness.click_on(harness.header(rectangle));
    assert_eq!(harness.selection().nodes(), [rectangle, number]);
    assert_eq!(harness.selection().active_node(), Some(rectangle));
    // Shift on the active node deselects it, its object with it.
    harness.shift_click_on(harness.header(rectangle));
    assert_eq!(harness.selection().nodes(), [number]);
    assert_eq!(harness.selection().objects(), []);
    // Nothing: every node deselected; Shift on nothing changes nothing.
    harness.click_on(harness.header(rectangle));
    harness.shift_click_on(harness.nowhere(0));
    assert_eq!(harness.selection().nodes(), [rectangle]);
    harness.click_on(harness.nowhere(0));
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.selection().objects(), [rectangle]);
}

#[test]
fn selected_nodes_lie_over_the_others_for_the_pointer_too() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    // Another node placed over the number, later in the graph: on top, until the number is
    // selected.
    let at = harness.laid(number);
    harness.edit(|document| {
        let other = document.add_node(koebi_doc::kinds::float::KIND);
        let other = other.expect("a node");
        let over = Point::new(at.x + 4.0, at.y);
        let places = [(number, Some(at)), (other, Some(over))];
        ops::place_nodes(document, &[], &places).expect("placed");
    });
    harness.frame();
    let other = harness.session.document().graph().nodes().last();
    let other = other.map(koebi_doc::Node::id).expect("a node");
    let inside = Point::new(at.x + 8.0, at.y + 2.0);
    let under = harness.view.camera.screen(harness.graph_rect(), inside);
    assert_eq!(harness.node_under(under), Some(other));
    harness
        .session
        .select(Owner(1), {
            let mut selection = harness.selection().clone();
            selection.select_node(number);
            selection
        })
        .expect("no gesture runs");
    harness.frame();
    assert_eq!(harness.node_under(under), Some(number));
    harness.click_on(under);
    assert_eq!(harness.selection().active_node(), Some(number));
}

#[test]
fn a_box_selects_the_nodes_it_crosses_and_shift_adds_them() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::new(document);
    harness.click_on(harness.header(rectangle));
    // From the top-left corner to the number: what it crosses alone, the rectangle's node
    // right of it deselected; no object among them, the objects stay.
    let from = harness.nowhere(0);
    let to = harness.on_screen(number).center();
    harness.drag_to(from, to);
    let drawn = harness.view.selecting.selection_box().expect("a box");
    assert_eq!(drawn, Rect::from_min_max(from, to));
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.view.selecting.selection_box(), None);
    let crossed = harness.crossed_by(drawn);
    assert!(crossed.contains(&number) && !crossed.contains(&rectangle));
    assert_eq!(harness.selection().nodes(), crossed);
    assert_eq!(harness.selection().objects(), [rectangle]);
    // Shift, from the bottom-right corner over the rectangle: added, and its object too.
    let from = harness.nowhere(3);
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.drag_to(from, harness.on_screen(rectangle).center());
    harness.button(MouseButton::Left, false);
    harness.hold(Modifiers::NONE);
    let nodes = harness.selection().nodes();
    assert!(
        nodes.contains(&rectangle) && nodes.contains(&number),
        "{nodes:?}"
    );
    assert_eq!(harness.selection().objects(), [rectangle]);
    // Escape while the button is down: no box, nothing changed.
    let before = harness.selection().clone();
    harness.drag_to(harness.nowhere(0), harness.nowhere(3));
    harness.press(Key::Escape);
    assert_eq!(harness.view.selecting.selection_box(), None);
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.selection(), &before);
}

#[test]
fn fields_and_another_editor_s_gesture_keep_the_nodes_as_they_are() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    // Up close, the number's field takes the click and the drag.
    harness.up_close(number, Vec2::new(60.0, 40.0));
    let field = ID.with(NODES).with(number.0).with(0);
    let at = harness.state.widget_rect(field).expect("a field").center();
    harness.click_on(at);
    assert_eq!(harness.selection().nodes(), []);
    harness.drag_to(at, at + MOTION);
    assert!(!harness.view.selecting.is_dragging());
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.placed(number), None);
    // Another editor's gesture: the selection and the nodes wait for it.
    let other = Owner(1);
    harness
        .session
        .begin(other, "Another")
        .expect("no gesture runs");
    let header = harness.header(number);
    harness.click_on(header);
    harness.drag_to(header, header + MOTION);
    harness.button(MouseButton::Left, false);
    // No box either: it could select nothing.
    let across = harness.graph_rect().inset(6.0).max;
    harness.drag_to(harness.nowhere(0), across);
    assert_eq!(harness.view.selecting.selection_box(), None);
    harness.button(MouseButton::Left, false);
    harness.move_to(header);
    harness.press(Key::G);
    harness.move_to(header + MOTION);
    assert!(!harness.view.selecting.is_dragging());
    assert!(harness.session.cancel(other));
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.placed(number), None);
}

#[test]
fn shift_dragging_from_a_node_draws_a_box() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::new(document);
    harness.click_on(harness.header(rectangle));
    let from = harness.header(number);
    harness.hold(Modifiers::LEFT_SHIFT);
    harness.drag_to(from, from + MOTION);
    assert!(harness.view.selecting.selection_box().is_some());
    harness.button(MouseButton::Left, false);
    harness.hold(Modifiers::NONE);
    assert_eq!(harness.placed(number), None);
    let nodes = harness.selection().nodes();
    assert!(
        nodes.contains(&rectangle) && nodes.contains(&number),
        "{nodes:?}"
    );
}

#[test]
fn objects_follow_their_nodes_in_object_mode_only() {
    let (mut document, page) = ops::new_document().expect("a document");
    let mut add = |shape| ops::add_shape(&mut document, page.stack, shape).expect("a shape");
    let square = add(ops::Shape::Rectangle(Vector::new(40.0, 20.0)));
    let ellipse = add(ops::Shape::Ellipse(Vector::new(10.0, 10.0)));
    let mut harness = Harness::new(document);
    harness.click_on(harness.header(ellipse));
    assert_eq!(harness.selection().objects(), [ellipse]);
    // A box from beside the square over its node alone: the square in place of the ellipse.
    let rect = harness.on_screen(square);
    let from = Vec2::new(rect.max.x + 2.0, rect.center().y);
    assert_eq!(harness.node_under(from), None);
    harness.drag_to(from, rect.center() + Vec2::new(0.0, 4.0));
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.selection().nodes(), [square]);
    assert_eq!(harness.selection().objects(), [square]);
    // In Edit mode, the objects edited stay as they are.
    harness
        .session
        .set_mode(Mode::Edit)
        .expect("no gesture runs");
    harness.click_on(harness.header(ellipse));
    assert_eq!(harness.selection().nodes(), [ellipse]);
    assert_eq!(harness.selection().objects(), [square]);
    harness.click_on(harness.nowhere(0));
    harness.drag_to(harness.nowhere(0), harness.nowhere(3));
    harness.button(MouseButton::Left, false);
    assert!(harness.selection().nodes().contains(&ellipse));
    assert_eq!(harness.selection().objects(), [square]);
}

/// A harness showing the nodes as boxes, the fill, the number and the rectangle between them,
/// the fill and the number selected, the rectangle active.
fn selected() -> Harness {
    let (document, rectangle, number, _) = document();
    let fill = fill_of(&document, rectangle);
    let mut harness = Harness::new(document);
    let zoom = harness.styles.zoom.readable_size / harness.style().header_height * 1.2;
    let shapes = &harness.view.shapes;
    let ends = [fill, rectangle].map(|node| shapes.rect(node).expect("laid out").center());
    let center = (ends[0] + ends[1]) * 0.5;
    harness.view.camera.zoom = f64::from(zoom);
    harness.view.camera.center = Point::new(f64::from(center.x), f64::from(center.y));
    harness.frame();
    harness.click_on(harness.header(fill));
    harness.shift_click_on(harness.header(number));
    harness.shift_click_on(harness.header(rectangle));
    assert_eq!(harness.selection().nodes().len(), 3);
    assert_eq!(harness.selection().active_node(), Some(rectangle));
    harness
}

#[test]
fn steady_frames_of_a_selection_a_box_and_a_move_allocate_nothing() {
    let mut harness = selected();
    let active = harness.selection().active_node().expect("an active node");
    for screen in ["nodes selected", "a box drawn", "a node dragged", "G"] {
        match screen {
            "a box drawn" => {
                let (from, to) = (harness.nowhere(0), harness.nowhere(3));
                harness.drag_to(from, (from + to) * 0.5);
            }
            "a node dragged" => {
                harness.button(MouseButton::Left, false);
                let from = harness.header(active);
                harness.drag_to(from, from + MOTION);
            }
            "G" => {
                harness.button(MouseButton::Left, false);
                harness.press(Key::G);
                harness.move_to(harness.pointer + MOTION);
            }
            _ => {}
        }
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of {screen} allocates");
    }
}

#[test]
fn the_node_graph_selection_golden() {
    // Selected nodes in the accent's border, the active one brighter, over the others; a box
    // being drawn.
    let mut harness = selected();
    let from = harness.nowhere(3);
    harness.drag_to(from, from - Vec2::new(80.0, 50.0));
    assert_golden(&mut harness, "node_graph_selection");
}
