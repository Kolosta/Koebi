//! Muting the Node Graph's nodes (#405, ADR 0034), M through the application's keymap: the
//! selected nodes that can be muted in one step, unmuted again once every one is; what cannot be
//! muted passed over, and refused alone with the Info editor saying why; what mutes nothing (a
//! field typed into, another editor's gesture); a muted node's look and its steady frames.

use koebi_core::input::Key;
use koebi_doc::kinds::{rectangle, transform_geometry};
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, SocketRef, ops};
use koebi_geom::{Point, Vector};

use super::Harness;
use super::edit::field;
use super::linking::{VALUE, numbers};
use crate::editors::golden::assert_golden;
use crate::operations::Outcome;

/// What the Info editor says when none of the selected nodes can be muted.
const REFUSED: &str = "None of the selected nodes can be muted: muting them would change nothing, \
    they have a visibility of their own, or this version does not know them.";

/// What it says beside those muted of the selected nodes that cannot be.
const KEPT: &str = "The selected nodes that cannot be muted stay as they are.";

/// A new document with a rectangle and two Transform geometry modifiers on it: the rectangle,
/// and the modifiers in the order they apply.
fn modified() -> (Document, NodeId, [NodeId; 2]) {
    let (mut document, page) = ops::new_document().expect("a document");
    let shape = ops::Shape::Rectangle(Vector::new(40.0, 20.0));
    let object = ops::add_shape(&mut document, page.stack, shape).expect("a shape");
    let modifiers = [(); 2].map(|()| {
        ops::add_modifier(&mut document, object, transform_geometry::KIND).expect("a modifier")
    });
    (document, object, modifiers)
}

impl Harness {
    /// Whether `node` is muted.
    #[track_caller]
    fn is_muted(&self, node: NodeId) -> bool {
        let graph = self.session.document().graph();
        graph.node(node).expect("a node").is_muted()
    }
}

#[test]
fn m_mutes_the_selected_nodes_in_one_step_and_unmutes_them_once_every_one_is() {
    let (document, _, [first, second]) = modified();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(first));
    harness.shift_click_on(harness.header(second));
    let steps = harness.steps().len();
    assert_eq!(harness.press_running(Key::M), [Outcome::Done(None)]);
    assert!(harness.is_muted(first) && harness.is_muted(second));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Mute"));
    // Every one muted: M unmutes them.
    assert_eq!(harness.press_running(Key::M), [Outcome::Done(None)]);
    assert!(!harness.is_muted(first) && !harness.is_muted(second));
    assert_eq!(harness.last_step().as_deref(), Some("Unmute"));
    // One muted, the other not: both muted.
    harness.edit(|document| ops::set_muted(document, second, true).expect("muted"));
    assert_eq!(harness.press_running(Key::M), [Outcome::Done(None)]);
    assert!(harness.is_muted(first) && harness.is_muted(second));
    assert_eq!(harness.session.undo(), Ok(true));
    assert!(!harness.is_muted(first) && harness.is_muted(second));
    // The selection as it was: muting selects nothing.
    let selected = harness.selection().nodes();
    assert!(
        selected.contains(&first) && selected.contains(&second),
        "{selected:?}"
    );
}

#[test]
fn what_cannot_be_muted_is_passed_over_and_refused_alone() {
    let (document, object, [first, _]) = modified();
    let mut harness = Harness::wiring(document);
    // An object has a visibility of its own.
    harness.click_on(harness.header(object));
    let steps = harness.steps().len();
    let refused = harness.press_running(Key::M);
    assert_eq!(refused, [Outcome::Refused(REFUSED.to_owned())]);
    assert!(!harness.is_muted(object));
    assert_eq!(harness.steps().len(), steps);
    // With a modifier: the modifier alone, and the Info editor says the object stays.
    harness.shift_click_on(harness.header(first));
    assert_eq!(
        harness.press_running(Key::M),
        [Outcome::Done(Some(KEPT.to_owned()))]
    );
    assert!(harness.is_muted(first) && !harness.is_muted(object));
}

#[test]
fn a_field_typed_into_or_another_editor_s_gesture_mutes_nothing() {
    let (document, _, [first, _]) = modified();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(first));
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    assert_eq!(harness.press_running(Key::M), []);
    harness.session.cancel(Owner(1));
    assert!(!harness.is_muted(first));
    // A number's field keeps its keys: M is a letter there.
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    harness.centered(c, VALUE);
    harness.click_widget(field(c, VALUE));
    assert_eq!(harness.press_running(Key::M), []);
    harness.press(Key::Escape);
}

/// A rectangle's geometry through a muted Transform geometry node, right of it.
fn passing() -> Document {
    let mut document = Document::new();
    let shape = document.add_node(rectangle::KIND).expect("a node");
    let muted = (document.add_node(transform_geometry::KIND)).expect("a node");
    let geometry = transform_geometry::GEOMETRY.index();
    let (output, input) = (SocketRef::new(shape, 0), SocketRef::new(muted, geometry));
    document.link(output, input).expect("a link");
    let places = [
        (shape, Point::new(0.0, 0.0)),
        (muted, Point::new(300.0, 0.0)),
    ];
    ops::place_nodes(
        &mut document,
        &[],
        &places.map(|(node, at)| (node, Some(at))),
    )
    .expect("placed");
    ops::set_muted(&mut document, muted, true).expect("muted");
    document
}

#[test]
fn what_a_muted_node_passes_is_drawn_where_both_its_sockets_show() {
    let mut harness = Harness::wiring(passing());
    let muted = harness.scene.line_count();
    let node = (harness.session.document().graph().nodes())
        .find(|node| node.is_muted())
        .map(koebi_doc::Node::id)
        .expect("a muted node");
    harness.edit(|document| ops::set_muted(document, node, false).expect("unmuted"));
    harness.frame();
    let unmuted = harness.scene.line_count();
    assert!(muted > unmuted, "{muted} lines muted, {unmuted} not");
    // Unused sockets hidden, its output shows none: nothing drawn across it.
    harness.view.is_showing_unused = false;
    harness.frame();
    let unmuted = harness.scene.line_count();
    harness.edit(|document| ops::set_muted(document, node, true).expect("muted"));
    harness.frame();
    assert_eq!(harness.scene.line_count(), unmuted);
}

#[test]
fn steady_frames_with_a_muted_node_allocate_nothing() {
    let mut harness = Harness::wiring(passing());
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame with a muted node allocates");
}

#[test]
fn the_node_graph_muted_golden() {
    // The Transform geometry node muted: its header untinted, its text dimmed, and the geometry
    // it passes drawn across it from its input to its output, under its sockets and labels.
    let mut harness = Harness::new(passing());
    harness.view.is_showing_unused = true;
    harness.view.is_framed = false;
    harness.frame();
    assert_golden(&mut harness, "node_graph_muted");
}
