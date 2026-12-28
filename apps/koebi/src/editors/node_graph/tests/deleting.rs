//! Deleting the Node Graph's nodes (#405), X or Delete through the application's keymap: the
//! selected nodes alone in one step that undo brings back, their links with them, the selection
//! left without them, their points and their marks; an object alone, what fed it staying
//! (#516), or with what only it uses through Ctrl+X; the document's output, its pages and their
//! stacks kept, which the Info editor says; what deletes nothing (no selection, a field typed
//! into, another editor's gesture).

use koebi_core::input::Key;
use koebi_doc::kinds::{self, path_object};
use koebi_doc::session::{Element, MarkRef, Owner, Part};
use koebi_doc::{NodeId, SocketRef, ops};

use super::edit::field;
use super::linking::{LAYERS, VALUE, numbers};
use super::{Harness, PRIMARY, document};
use crate::operations::Outcome;

/// What the Info editor says of the nodes a deletion keeps.
const KEPT: &str =
    "The document's output, its pages and their stacks stay: the document needs them.";

impl Harness {
    /// The first node of the kind whose id is `id`.
    #[track_caller]
    fn of_kind(&self, id: &str) -> NodeId {
        let graph = self.session.document().graph();
        let mut nodes = graph.nodes().filter(|node| node.kind().id() == id);
        nodes
            .next()
            .map(koebi_doc::Node::id)
            .expect("a node of its kind")
    }

    /// Whether `node` is in the document's graph.
    fn has(&self, node: NodeId) -> bool {
        self.session.document().graph().node(node).is_some()
    }
}

#[test]
fn x_deletes_the_selected_nodes_and_their_links_in_one_step_that_undo_brings_back() {
    let (document, [a, b, c], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    harness.shift_click_on(harness.header(b));
    let steps = harness.steps().len();
    assert_eq!(harness.press_running(Key::X), [Outcome::Done(None)]);
    assert!(!harness.has(b) && !harness.has(c));
    assert!(harness.has(a) && harness.has(merge));
    // The link of the second number with it; the first number's kept.
    assert_eq!(harness.sources(merge, LAYERS), [a]);
    // What went left the selection, in the same step.
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Delete"));
    assert_eq!(harness.session.undo(), Ok(true));
    assert!(harness.has(b) && harness.has(c));
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
    let selected = harness.selection().nodes();
    assert!(
        selected.contains(&b) && selected.contains(&c),
        "{selected:?}"
    );
}

// Issue #516: X deleted what fed an object with it.
#[test]
fn delete_leaves_what_fed_an_object_and_ctrl_x_takes_what_only_it_uses() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    // What feeds it, as the new shape has it: its geometry, its paints and its transform; and
    // the number linked into its paints.
    let fed = {
        let graph = harness.session.document().graph();
        let into = graph
            .links_of(rectangle)
            .filter(|link| link.to.node == rectangle);
        let from = into
            .map(|link| link.from.node)
            .filter(|&node| node != number);
        from.collect::<Vec<_>>()
    };
    let paints = {
        let graph = harness.session.document().graph();
        let into = graph.links_into(SocketRef::new(rectangle, path_object::PAINTS.index()));
        let from = into.iter().filter_map(|&link| graph.link_of(link));
        let from = from
            .map(|link| link.from.node)
            .filter(|&node| node != number);
        from.collect::<Vec<_>>()
    };
    assert_ne!(paints, []);
    assert!(paints.iter().all(|paint| fed.contains(paint)), "{fed:?}");
    harness.click_on(harness.header(rectangle));
    assert_ne!(harness.selection().objects(), []);
    // X: the object alone; what fed it stays, unlinked from it.
    assert_eq!(harness.press_running(Key::Delete), [Outcome::Done(None)]);
    assert!(!harness.has(rectangle) && harness.has(number));
    assert!(fed.iter().all(|&node| harness.has(node)), "{fed:?}");
    // Its object gone from the selection with its node.
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.selection().objects(), []);
    assert_eq!(harness.last_step().as_deref(), Some("Delete"));
    // Ctrl+X: with what only it used, in one step that undo brings back.
    assert_eq!(harness.session.undo(), Ok(true));
    assert!(harness.has(rectangle));
    harness.frame();
    harness.click_on(harness.header(rectangle));
    let steps = harness.steps().len();
    assert_eq!(
        harness.chord_running(PRIMARY, Key::X),
        [Outcome::Done(None)]
    );
    // The number, which fed only it, goes too.
    assert!(!harness.has(rectangle) && !harness.has(number));
    assert!(
        paints.iter().all(|&paint| !harness.has(paint)),
        "{paints:?}"
    );
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Delete with Inputs"));
    assert_eq!(harness.session.undo(), Ok(true));
    assert!(harness.has(rectangle));
    assert!(paints.iter().all(|&paint| harness.has(paint)), "{paints:?}");
}

#[test]
fn what_went_leaves_the_selection_with_its_points_and_its_marks() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    // A point of the rectangle, and a mark naming the number as its stroke, selected as the
    // Viewport's Edit and Line Mark modes would.
    let point = Element {
        object: rectangle,
        subpath: 0,
        anchor: 0,
        part: Part::Point,
    };
    let mark = MarkRef {
        stroke: number,
        index: 0,
    };
    harness.click_on(harness.header(rectangle));
    harness.shift_click_on(harness.header(number));
    harness.edit(|document| {
        let mut selection = document.selection().clone();
        selection.select_element(point);
        selection.set_active_element(Some(point));
        selection.select_mark(mark);
        document.select(selection, "Select");
    });
    assert_eq!(harness.press_running(Key::X), [Outcome::Done(None)]);
    let selection = harness.selection();
    assert_eq!(selection.elements(), []);
    assert_eq!(selection.active_element(), None);
    assert_eq!(selection.marks(), []);
    // Undo brings them back with what they name.
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.selection().elements(), [point]);
    assert_eq!(harness.selection().marks(), [mark]);
}

#[test]
fn the_document_s_output_its_pages_and_their_stacks_stay_and_the_info_editor_says_so() {
    let (document, _, number, _) = document();
    let mut harness = Harness::wiring(document);
    let (output, page) = (
        harness.of_kind(kinds::document::KIND.id),
        harness.of_kind(kinds::page::KIND.id),
    );
    let stack = ops::page_stack(harness.session.document(), page).expect("its stack");
    harness.click_on(harness.header(output));
    harness.shift_click_on(harness.header(page));
    harness.shift_click_on(harness.header(stack));
    let steps = harness.steps().len();
    // Those alone: nothing goes, no step, a warning.
    let refused = harness.press_running(Key::X);
    assert_eq!(refused, [Outcome::Refused(KEPT.to_owned())]);
    assert!(harness.has(output) && harness.has(page) && harness.has(stack));
    assert_eq!(harness.steps().len(), steps);
    // With a number: it goes, they stay selected, and the Info editor says why.
    harness.shift_click_on(harness.header(number));
    let steps = harness.steps().len();
    let done = harness.press_running(Key::X);
    assert_eq!(done, [Outcome::Done(Some(KEPT.to_owned()))]);
    assert!(!harness.has(number));
    assert!(harness.has(output) && harness.has(page) && harness.has(stack));
    let mut kept = vec![output, page, stack];
    kept.sort_unstable();
    assert_eq!(harness.selection().nodes(), kept);
    assert_eq!(harness.steps().len(), steps + 1);
}

#[test]
fn nothing_selected_a_field_typed_into_or_another_editor_s_gesture_delete_nothing() {
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    // Nothing selected: nothing to run.
    assert_eq!(harness.press_running(Key::X), []);
    assert_eq!(harness.chord_running(PRIMARY, Key::X), []);
    // Another editor's gesture: it waits.
    harness.click_on(harness.header(c));
    let steps_selected = harness.steps().len();
    assert_eq!(steps_selected, steps + 1);
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    assert_eq!(harness.press_running(Key::X), []);
    assert_eq!(harness.chord_running(PRIMARY, Key::X), []);
    harness.session.cancel(Owner(1));
    assert!(harness.has(c));
    // A field typed into keeps its keys: X is a letter there.
    harness.centered(c, VALUE);
    harness.click_widget(field(c, VALUE));
    assert_eq!(harness.press_running(Key::X), []);
    assert_eq!(harness.press_running(Key::Delete), []);
    assert_eq!(harness.chord_running(PRIMARY, Key::X), []);
    assert!(harness.has(c));
    harness.press(Key::Escape);
    assert_eq!(harness.steps().len(), steps_selected);
}
