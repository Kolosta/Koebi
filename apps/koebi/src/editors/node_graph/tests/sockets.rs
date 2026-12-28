//! The unused sockets of the Node Graph's nodes, shown unless a node hides them (#511, ADR
//! 0040): a new node shows every socket; Ctrl+H, through the application's keymap, hides those
//! of the selected nodes in one step, and shows them once every one hides them; the node keeps
//! it in the document, apart from the bar's switch, which hides every node's and edits nothing;
//! what hides nothing (H alone, a field typed into, another editor's gesture); steady frames;
//! a golden of a node hiding its unused ones, beside `node_graph_up_close`, which shows the same
//! node with every socket.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers};
use koebi_doc::kinds::path_object;
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, ops};
use koebi_geom::Vector;

use super::edit::field;
use super::linking::{VALUE, numbers};
use super::{Harness, document};
use crate::editors::golden::assert_golden;
use crate::operations::Outcome;

/// A row per output and input of a path object: every socket shown.
const ALL: usize = path_object::KIND.outputs.len() + path_object::KIND.inputs.len();

impl Harness {
    /// Presses Ctrl+H, runs what it triggered as the window does, then draws a frame. Returns
    /// what was said.
    fn ctrl_h(&mut self) -> Vec<Outcome> {
        self.hold(Modifiers::LEFT_CTRL);
        let said = self.press_running(Key::H);
        self.hold(Modifiers::NONE);
        said
    }

    /// How many rows `node` shows.
    #[track_caller]
    fn rows(&self, node: NodeId) -> usize {
        self.view.shapes.rows_shown(node).len()
    }

    /// Whether `node` hides its unused sockets, as the document says.
    #[track_caller]
    fn is_hidden(&self, node: NodeId) -> bool {
        let graph = self.session.document().graph();
        graph.node(node).expect("a node").is_hiding_unused
    }
}

#[test]
fn ctrl_h_hides_the_unused_sockets_of_the_selected_nodes_and_shows_them_once_every_one_does() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    // A new node shows every socket.
    assert!(!harness.is_hidden(rectangle) && !harness.is_hidden(number));
    let beside = harness.rows(number);
    assert_eq!(harness.rows(rectangle), ALL);
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    // The rectangle alone, in one step: the number, not selected, as it was.
    assert!(harness.is_hidden(rectangle) && !harness.is_hidden(number));
    let hidden = harness.rows(rectangle);
    assert!(hidden < ALL, "{hidden} rows of {ALL}");
    assert_eq!(harness.rows(number), beside);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Hide Unused Sockets"));
    // Every one hides them: Ctrl+H shows them.
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    assert!(!harness.is_hidden(rectangle));
    assert_eq!(harness.rows(rectangle), ALL);
    assert_eq!(harness.last_step().as_deref(), Some("Show Unused Sockets"));
    // One hides them, the other not: both hide them, and undo gives the first back.
    harness.edit(|document| {
        ops::hide_unused(document, &[], &[number], true).expect("hidden");
    });
    harness.shift_click_on(harness.header(number));
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    assert!(harness.is_hidden(rectangle) && harness.is_hidden(number));
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert!(!harness.is_hidden(rectangle) && harness.is_hidden(number));
    assert_eq!(harness.rows(rectangle), ALL);
    // The selection as it was: hiding sockets selects nothing.
    let selected = harness.selection().nodes();
    assert!(
        selected.contains(&rectangle) && selected.contains(&number),
        "{selected:?}"
    );
}

/// A new document with two rectangles: their objects.
fn two_rectangles() -> (Document, [NodeId; 2]) {
    let (mut document, page) = ops::new_document().expect("a document");
    let objects = [(); 2].map(|()| {
        let shape = ops::Shape::Rectangle(Vector::new(40.0, 20.0));
        ops::add_shape(&mut document, page.stack, shape).expect("a shape")
    });
    (document, objects)
}

#[test]
fn a_node_hiding_its_unused_sockets_keeps_them_apart_from_the_switch_which_edits_nothing() {
    let (document, [first, second]) = two_rectangles();
    let mut harness = Harness::wiring(document);
    harness.edit(|document| {
        ops::hide_unused(document, &[], &[first], true).expect("hidden");
    });
    harness.frame();
    let hidden = harness.rows(first);
    assert!(hidden < ALL, "{hidden} rows of {ALL}");
    assert_eq!(harness.rows(second), ALL);
    // The switch hides every node's, and leaves the document as it is.
    let (steps, revision) = (harness.steps(), harness.session.document().revision());
    harness.view.is_hiding_unused = true;
    harness.frame();
    assert_eq!(harness.rows(second), hidden);
    assert!(!harness.is_hidden(second));
    assert_eq!(harness.steps(), steps);
    assert_eq!(harness.session.document().revision(), revision);
    // Off again: the first keeps them hidden, the second shows them.
    harness.view.is_hiding_unused = false;
    harness.frame();
    assert_eq!((harness.rows(first), harness.rows(second)), (hidden, ALL));
}

#[test]
fn h_alone_a_field_typed_into_or_another_editor_s_gesture_hides_nothing() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    assert_eq!(harness.press_running(Key::H), []);
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    assert_eq!(harness.ctrl_h(), []);
    harness.session.cancel(Owner(1));
    assert!(!harness.is_hidden(rectangle));
    assert_eq!(harness.steps().len(), steps);
    // A number's field keeps its keys.
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    harness.centered(c, VALUE);
    harness.click_widget(field(c, VALUE));
    assert_eq!(harness.ctrl_h(), []);
    harness.press(Key::Escape);
    assert!(!harness.is_hidden(c));
}

#[test]
fn steady_frames_with_a_node_hiding_its_unused_sockets_allocate_nothing() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.edit(|document| {
        ops::hide_unused(document, &[], &[rectangle], true).expect("hidden");
    });
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame with a node hiding its sockets allocates"
    );
}

#[test]
fn the_node_graph_unused_hidden_golden() {
    // The rectangle's object node of `node_graph_up_close`, framed alike, hiding its unused
    // sockets: the output its stack reads, the inputs a link enters or a field shows.
    let (mut document, rectangle, ..) = document();
    ops::hide_unused(&mut document, &[], &[rectangle], true).expect("hidden");
    let mut harness = Harness::new(document);
    harness.up_close(rectangle, Vec2::new(100.0, 80.0));
    assert_golden(&mut harness, "node_graph_unused_hidden");
}
