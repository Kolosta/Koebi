//! Math nodes in the Node Graph (#521): their operation is a choice listed under the headings
//! of its groups, which the keys pass over, one step; what they compute shows where it goes;
//! nothing is cut in any language, steady frames allocate nothing, and how a Math node looks.

use koebi_core::Vec2;
use koebi_core::input::Key;
use koebi_doc::kinds::{math, path_object, vector_math};
use koebi_doc::{MathOp, NodeId, SocketRef, SocketValue, Value, ops, transforms};
use koebi_ui::{MENU_CHOOSE, MENU_NEXT};

use super::edit::field;
use super::{Harness, document};
use crate::editors::golden::assert_golden;

/// [`document`]'s editor, a Math node multiplying 3 by 4 into its rectangle's rotation: the
/// editor, the rectangle and the node.
fn with_math() -> (Harness, NodeId, NodeId) {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::new(document);
    let mut node = NodeId(0);
    harness.edit(|document| {
        node = document.add_node(math::KIND).expect("a math node");
        let op = MathOp::Multiply.into_value();
        for (input, value) in [
            (math::OPERATION.index(), op),
            (math::A.index(), Value::Float(3.0)),
            (math::B.index(), Value::Float(4.0)),
        ] {
            ops::set_property(document, node, input, value).expect("set");
        }
        let from = SocketRef::new(node, math::VALUE.index());
        let to = SocketRef::new(rectangle, path_object::ROTATION.index());
        document.link(from, to).expect("a link");
    });
    harness.frame();
    (harness, rectangle, node)
}

#[test]
fn an_operation_is_chosen_under_its_group_s_heading_in_one_step() {
    let (mut harness, rectangle, node) = with_math();
    let turn = |harness: &Harness| {
        let graph = harness.session.document().graph();
        transforms::local(graph, rectangle)
            .expect("an object")
            .rotation
    };
    assert_eq!(turn(&harness), 12.0);
    let operation = field(node, math::OPERATION.index());
    harness.centered(node, math::OPERATION.index());
    let steps = harness.steps().len();
    harness.click_widget(operation);
    assert_eq!(harness.view.fields.open(), Some(operation));
    // Down from the top: the eight functions under their heading, then past the comparisons'
    // heading, Minimum.
    for _ in 0..9 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    harness.frame();
    let chosen = harness.value(node, math::OPERATION.index());
    assert_eq!(MathOp::from_value(&chosen), Some(MathOp::Minimum));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(
        harness.steps().last().map(String::as_str),
        Some("Operation")
    );
    // What it feeds follows.
    assert_eq!(turn(&harness), 3.0);
}

#[test]
fn math_nodes_and_their_menus_cut_no_label_in_any_language() {
    // A Math and a Vector Math node, each operation menu open in turn, in every language: the
    // nodes' labels and fields, the menus' operations and headings.
    let (mut harness, rectangle, node) = with_math();
    let mut vectors = NodeId(0);
    harness.edit(|document| {
        vectors = document
            .add_node(vector_math::KIND)
            .expect("a vector math node");
        let from = SocketRef::new(vectors, vector_math::VECTOR.index());
        let to = SocketRef::new(rectangle, path_object::LOCATION.index());
        document.link(from, to).expect("a link");
    });
    harness.frame();
    let operations = [
        (node, math::OPERATION.index()),
        (vectors, vector_math::OPERATION.index()),
    ];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            for (node, input) in operations {
                harness.centered(node, input);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}");
                let operation = field(node, input);
                harness.click_widget(operation);
                harness.frame();
                assert_eq!(harness.view.fields.open(), Some(operation), "{code}");
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}, its menu open");
                harness.press(Key::Escape);
                harness.frame();
                assert_eq!(harness.view.fields.open(), None, "{code}");
            }
        });
    }
}

#[test]
fn steady_frames_of_a_math_node_and_its_menu_allocate_nothing() {
    let (mut harness, _, node) = with_math();
    for screen in ["a math node", "its operation menu"] {
        if screen == "its operation menu" {
            harness.centered(node, math::OPERATION.index());
            harness.click_widget(field(node, math::OPERATION.index()));
        }
        for _ in 0..3 {
            harness.frame();
        }
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "a steady frame of {screen} allocates");
    }
    assert!(harness.view.fields.open().is_some());
}

#[test]
fn the_node_graph_math_golden() {
    // A Math node's fields: its operation, its three numbers and its clamp.
    let (mut harness, _, node) = with_math();
    let width = harness.width(node);
    harness.up_close(node, Vec2::new(width * 0.5, 100.0));
    assert_golden(&mut harness, "node_graph_math");
}

#[test]
fn the_node_graph_math_menu_golden() {
    // Its operations listed under the headings of their groups, the one chosen marked.
    let (mut harness, _, node) = with_math();
    let operation = field(node, math::OPERATION.index());
    harness.centered(node, math::OPERATION.index());
    harness.click_widget(operation);
    harness.frame();
    assert_golden(&mut harness, "node_graph_math_menu");
}
