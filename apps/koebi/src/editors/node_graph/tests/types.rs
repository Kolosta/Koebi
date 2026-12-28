//! Nodes of several data types in the Node Graph (ADR 0039, #521), the logic nodes: a node's
//! Type row gives it another kind of its family in one step, the node kept;
//! nothing is cut in any language, steady frames allocate nothing, and how they look.

use koebi_core::Vec2;
use koebi_core::input::Key;
use koebi_doc::kinds::{boolean_math, compare, path_object, switch};
use koebi_doc::{
    BooleanMathOp, CompareOp, KindRef, NodeId, Selection, SocketRef, SocketValue, Value,
    VectorCompareMode, ops, transforms,
};
use koebi_ui::{MENU_CHOOSE, MENU_NEXT, WidgetId};

use super::super::NODES;
use super::super::rows::TYPE_ROW;
use super::edit::field;
use super::{Harness, ID, document};
use crate::editors::golden::assert_golden;
use crate::operations::APPLICATION;

/// The Type row of `node`.
fn type_row(node: NodeId) -> WidgetId {
    ID.with(NODES).with(node.0).with(TYPE_ROW)
}

/// [`document`]'s editor and its logic nodes.
struct Logic {
    harness: Harness,
    rectangle: NodeId,
    compare: NodeId,
    boolean: NodeId,
    switch: NodeId,
    /// A Compare of vectors, its result in the Boolean Math node's B, which Not does not read.
    vectors: NodeId,
}

/// [`document`]'s editor, its rectangle turned 10 or 20 by a Switch of numbers as a Boolean
/// Math node's Not of a Compare says: 2 is less than 3, so the switch is off, 10.
fn with_logic() -> Logic {
    let (document, rectangle, ..) = document();
    let mut harness = Harness::new(document);
    let [mut compare, mut boolean, mut switch, mut vectors] = [NodeId(0); 4];
    harness.edit(|document| {
        compare = document.add_node(compare::float::KIND).expect("a compare");
        boolean = document
            .add_node(boolean_math::KIND)
            .expect("a boolean math");
        switch = document.add_node(switch::float::KIND).expect("a switch");
        vectors = document.add_node(compare::vector::KIND).expect("a compare");
        for (node, input, value) in [
            (
                compare,
                compare::float::OPERATION.index(),
                CompareOp::LessThan.into_value(),
            ),
            (compare, compare::float::A.index(), Value::Float(2.0)),
            (compare, compare::float::B.index(), Value::Float(3.0)),
            (
                boolean,
                boolean_math::OPERATION.index(),
                BooleanMathOp::Not.into_value(),
            ),
            (switch, switch::float::FALSE.index(), Value::Float(10.0)),
            (switch, switch::float::TRUE.index(), Value::Float(20.0)),
            (
                vectors,
                compare::vector::MODE.index(),
                VectorCompareMode::Length.into_value(),
            ),
        ] {
            ops::set_property(document, node, input, value).expect("set");
        }
        for (from, to) in [
            (
                SocketRef::new(compare, compare::float::RESULT.index()),
                SocketRef::new(boolean, boolean_math::A.index()),
            ),
            (
                SocketRef::new(vectors, compare::vector::RESULT.index()),
                SocketRef::new(boolean, boolean_math::B.index()),
            ),
            (
                SocketRef::new(boolean, boolean_math::BOOLEAN.index()),
                SocketRef::new(switch, switch::float::SWITCH.index()),
            ),
            (
                SocketRef::new(switch, switch::float::OUTPUT.index()),
                SocketRef::new(rectangle, path_object::ROTATION.index()),
            ),
        ] {
            document.link(from, to).expect("a link");
        }
    });
    harness.frame();
    Logic {
        harness,
        rectangle,
        compare,
        boolean,
        switch,
        vectors,
    }
}

#[test]
fn the_type_row_gives_a_node_another_type_in_one_step_and_keeps_the_node() {
    let Logic {
        mut harness,
        rectangle,
        switch,
        ..
    } = with_logic();
    let turn = |harness: &Harness| {
        let graph = harness.session.document().graph();
        transforms::local(graph, rectangle)
            .expect("an object")
            .rotation
    };
    assert_eq!(turn(&harness), 10.0);
    let mut selection = Selection::default();
    selection.select_node(switch);
    harness
        .session
        .select(APPLICATION, selection)
        .expect("selected");
    harness.centered(switch, switch::float::SWITCH.index());
    let steps = harness.steps().len();
    let row = type_row(switch);
    harness.click_widget(row);
    assert_eq!(harness.view.fields.open(), Some(row));
    // Down from the top: Number, then Whole Number.
    for _ in 0..2 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_CHOOSE);
    harness.frame();
    harness.frame();
    let kind_of = |harness: &Harness| match harness
        .shown_graph()
        .node(switch)
        .map(koebi_doc::Node::kind)
    {
        Some(KindRef::Static(kind)) => kind.id,
        _ => "",
    };
    assert_eq!(kind_of(&harness), switch::int::KIND.id);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.steps().last().map(String::as_str), Some("Type"));
    // The same node: selected, linked on the sockets of the same names.
    assert_eq!(harness.session.selection().nodes(), [switch]);
    let graph = harness.shown_graph();
    let into = SocketRef::new(switch, switch::int::SWITCH.index());
    assert_eq!(graph.links_into(into).len(), 1);
    let from = SocketRef::new(switch, switch::int::OUTPUT.index());
    assert_eq!(graph.links_from(from).count(), 1);
    // Undone, the numbers come back.
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(kind_of(&harness), switch::float::KIND.id);
    assert_eq!(turn(&harness), 10.0);
}

#[test]
fn logic_nodes_and_their_menus_cut_no_label_in_any_language() {
    // The Type menus of a Switch and a Compare, and the menus of the operations and of a
    // vectors' comparison, each open in turn, in every language.
    let Logic {
        mut harness,
        compare,
        boolean,
        switch,
        vectors,
        ..
    } = with_logic();
    let menus = [
        (switch, type_row(switch)),
        (compare, type_row(compare)),
        (compare, field(compare, compare::float::OPERATION.index())),
        (boolean, field(boolean, boolean_math::OPERATION.index())),
        (vectors, field(vectors, compare::vector::MODE.index())),
    ];
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            for (node, menu) in menus {
                harness.centered(node, 0);
                harness.frame();
                let cut: Vec<_> = harness.state.truncated_labels().collect();
                assert_eq!(cut, Vec::<&str>::new(), "{code}");
                harness.click_widget(menu);
                harness.frame();
                assert_eq!(harness.view.fields.open(), Some(menu), "{code}");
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
fn steady_frames_of_logic_nodes_and_a_type_menu_allocate_nothing() {
    let Logic {
        mut harness,
        switch,
        ..
    } = with_logic();
    for screen in ["logic nodes", "a type menu"] {
        if screen == "a type menu" {
            harness.centered(switch, switch::float::SWITCH.index());
            harness.click_widget(type_row(switch));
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
fn the_node_graph_switch_golden() {
    // A Switch of numbers: its Type row below its output, its switch linked, its two numbers.
    let Logic {
        mut harness,
        switch,
        ..
    } = with_logic();
    let width = harness.width(switch);
    harness.up_close(switch, Vec2::new(width * 0.5, 60.0));
    assert_golden(&mut harness, "node_graph_switch");
}

#[test]
fn the_node_graph_type_menu_golden() {
    // A Switch's types, the one it has marked.
    let Logic {
        mut harness,
        switch,
        ..
    } = with_logic();
    harness.centered(switch, switch::float::SWITCH.index());
    harness.click_widget(type_row(switch));
    harness.frame();
    assert_golden(&mut harness, "node_graph_type_menu");
}
