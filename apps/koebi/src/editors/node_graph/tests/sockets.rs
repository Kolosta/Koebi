//! The unused sockets of the Node Graph's nodes, shown by node (#405, ADR 0035): Ctrl+H, through
//! the application's keymap, shows those of the selected nodes in one step, and hides them once
//! every one shows them; the node keeps it in the document, apart from the bar's switch, which
//! edits nothing; what shows nothing (H alone, a field typed into, another editor's gesture);
//! steady frames.

use koebi_core::input::{Key, Modifiers};
use koebi_doc::kinds::path_object;
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, ops};
use koebi_geom::Vector;

use super::edit::field;
use super::linking::{VALUE, numbers};
use super::{Harness, document};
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

    /// Whether `node` shows its unused sockets, as the document says.
    #[track_caller]
    fn is_shown(&self, node: NodeId) -> bool {
        let graph = self.session.document().graph();
        graph.node(node).expect("a node").is_showing_unused
    }
}

#[test]
fn ctrl_h_shows_the_unused_sockets_of_the_selected_nodes_and_hides_them_once_every_one_does() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    harness.view.is_showing_unused = false;
    harness.frame();
    let (hidden, beside) = (harness.rows(rectangle), harness.rows(number));
    assert!(hidden < ALL, "{hidden} rows of {ALL}");
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    // The rectangle alone, in one step: the number, not selected, as it was.
    assert!(harness.is_shown(rectangle) && !harness.is_shown(number));
    assert_eq!(
        (harness.rows(rectangle), harness.rows(number)),
        (ALL, beside)
    );
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Show Unused Sockets"));
    // Every one shows them: Ctrl+H hides them.
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    assert!(!harness.is_shown(rectangle));
    assert_eq!(harness.rows(rectangle), hidden);
    assert_eq!(harness.last_step().as_deref(), Some("Hide Unused Sockets"));
    // One shows them, the other not: both show them, and undo gives the first back.
    harness.edit(|document| {
        ops::show_unused(document, &[], &[number], true).expect("shown");
    });
    harness.shift_click_on(harness.header(number));
    assert_eq!(harness.ctrl_h(), [Outcome::Done(None)]);
    assert!(harness.is_shown(rectangle) && harness.is_shown(number));
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert!(!harness.is_shown(rectangle) && harness.is_shown(number));
    assert_eq!(harness.rows(rectangle), hidden);
    // The selection as it was: showing sockets selects nothing.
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
fn a_node_showing_its_unused_sockets_keeps_them_apart_from_the_switch_which_edits_nothing() {
    let (document, [first, second]) = two_rectangles();
    let mut harness = Harness::wiring(document);
    harness.view.is_showing_unused = false;
    harness.frame();
    let hidden = harness.rows(second);
    assert!(hidden < ALL, "{hidden} rows of {ALL}");
    harness.edit(|document| {
        ops::show_unused(document, &[], &[first], true).expect("shown");
    });
    harness.frame();
    assert_eq!((harness.rows(first), harness.rows(second)), (ALL, hidden));
    // The switch shows every node's, and leaves the document as it is.
    let (steps, revision) = (harness.steps(), harness.session.document().revision());
    harness.view.is_showing_unused = true;
    harness.frame();
    assert_eq!(harness.rows(second), ALL);
    assert!(!harness.is_shown(second));
    assert_eq!(harness.steps(), steps);
    assert_eq!(harness.session.document().revision(), revision);
    // Off again: the first keeps them, the second hides them.
    harness.view.is_showing_unused = false;
    harness.frame();
    assert_eq!((harness.rows(first), harness.rows(second)), (ALL, hidden));
}

#[test]
fn h_alone_a_field_typed_into_or_another_editor_s_gesture_shows_nothing() {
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
    assert!(!harness.is_shown(rectangle));
    assert_eq!(harness.steps().len(), steps);
    // A number's field keeps its keys.
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    harness.centered(c, VALUE);
    harness.click_widget(field(c, VALUE));
    assert_eq!(harness.ctrl_h(), []);
    harness.press(Key::Escape);
    assert!(!harness.is_shown(c));
}

#[test]
fn steady_frames_with_a_node_showing_its_unused_sockets_allocate_nothing() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    harness.view.is_showing_unused = false;
    harness.edit(|document| {
        ops::show_unused(document, &[], &[rectangle], true).expect("shown");
    });
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame with a node showing its sockets allocates"
    );
}
