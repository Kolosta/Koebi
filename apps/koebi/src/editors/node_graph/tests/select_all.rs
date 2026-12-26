//! Selecting every node of the Node Graph (#405), through the application's keymap: A selects
//! them all, Alt+A none, Ctrl+I those not selected, each one step; in Object mode the objects of
//! the nodes that change follow them, in Edit mode they stay, and hidden objects follow neither
//! these nor a box; what selects nothing (a field typed into, another editor's gesture).

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::kinds::path_object;
use koebi_doc::session::Owner;
use koebi_doc::{Mode, NodeId, Selection, Value, ops};

use super::edit::field;
use super::linking::{VALUE, numbers};
use super::{Harness, document};
use crate::operations::{APPLICATION, Outcome};

/// The primary modifier Ctrl+I holds: Command on Apple's systems.
#[cfg(target_vendor = "apple")]
const PRIMARY: Modifiers = Modifiers::LEFT_GUI;
#[cfg(not(target_vendor = "apple"))]
const PRIMARY: Modifiers = Modifiers::LEFT_CTRL;

impl Harness {
    /// Presses `key` with `modifiers` held, runs what it triggered, and draws a frame.
    fn chord_running(&mut self, modifiers: Modifiers, key: Key) -> Vec<Outcome> {
        self.hold(modifiers);
        let said = self.press_running(key);
        self.hold(Modifiers::NONE);
        said
    }

    /// Every node of the document, in the graph's order.
    fn every_node(&self) -> Vec<NodeId> {
        let graph = self.session.document().graph();
        graph.nodes().map(koebi_doc::Node::id).collect()
    }
}

#[test]
fn a_alt_a_and_ctrl_i_select_every_node_none_or_the_others_their_objects_following() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(number));
    assert_eq!(harness.press_running(Key::A), [Outcome::Done(None)]);
    assert_eq!(harness.selection().nodes(), harness.every_node());
    assert_eq!(harness.selection().active_node(), Some(number));
    assert_eq!(harness.selection().objects(), [rectangle]);
    // Every one selected: A selects nothing more.
    assert_eq!(harness.press_running(Key::A), []);
    assert_eq!(
        harness.chord_running(Modifiers::LEFT_ALT, Key::A),
        [Outcome::Done(None)]
    );
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.selection().objects(), []);
    // The number alone, then the others: the rectangle's object with its node.
    harness.click_on(harness.header(number));
    let steps = harness.steps().len();
    assert_eq!(
        harness.chord_running(PRIMARY, Key::I),
        [Outcome::Done(None)]
    );
    let others: Vec<_> = (harness.every_node().into_iter())
        .filter(|&node| node != number)
        .collect();
    assert_eq!(harness.selection().nodes(), others);
    assert_eq!(harness.selection().objects(), [rectangle]);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.selection().nodes(), [number]);
}

#[test]
fn in_edit_mode_the_objects_stay_as_they_are() {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::wiring(document);
    let mut selection = Selection::default();
    selection.select(rectangle);
    (harness.session)
        .select(APPLICATION, selection)
        .expect("no gesture runs");
    harness
        .session
        .set_mode(Mode::Edit)
        .expect("an object to edit");
    harness.frame();
    assert_eq!(harness.press_running(Key::A), [Outcome::Done(None)]);
    assert_eq!(
        harness.chord_running(Modifiers::LEFT_ALT, Key::A),
        [Outcome::Done(None)]
    );
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.selection().objects(), [rectangle]);
}

#[test]
fn a_hidden_object_follows_neither_a_nor_a_box() {
    let (mut document, rectangle, ..) = document();
    let visible = path_object::VISIBLE.index();
    ops::set_property(&mut document, rectangle, visible, Value::Bool(false)).expect("an input");
    let mut harness = Harness::wiring(document);
    assert_eq!(harness.selection().objects(), []);
    assert_eq!(harness.press_running(Key::A), [Outcome::Done(None)]);
    assert!(harness.selection().contains_node(rectangle));
    assert_eq!(harness.selection().objects(), []);
    // A box over every node, none selected: the same.
    harness.chord_running(Modifiers::LEFT_ALT, Key::A);
    harness.drag_to(harness.nowhere(0), harness.nowhere(3));
    harness.button(MouseButton::Left, false);
    assert!(harness.selection().contains_node(rectangle));
    assert_eq!(harness.selection().objects(), []);
}

#[test]
fn a_field_typed_into_or_another_editor_s_gesture_selects_nothing() {
    let (document, ..) = document();
    let mut harness = Harness::wiring(document);
    (harness.session)
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    assert_eq!(harness.press_running(Key::A), []);
    harness.session.cancel(Owner(1));
    assert_eq!(harness.selection().nodes(), []);
    // A number's field keeps its keys: A is a letter there.
    let (document, [_, _, c], ..) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    harness.centered(c, VALUE);
    harness.click_widget(field(c, VALUE));
    assert_eq!(harness.press_running(Key::A), []);
    harness.press(Key::Escape);
    assert_eq!(harness.selection().nodes(), [c]);
}
