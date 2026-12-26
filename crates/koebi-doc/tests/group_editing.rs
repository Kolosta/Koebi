//! The Node Graph's operations inside node groups (ADR 0036): each acts in the graph at an
//! address, its edits reaching it inside the group, as one step undone exactly, and the group's
//! uses evaluate what they made; grouping and ungrouping there; where entering a use leads;
//! the node selection's graph.

mod tint;

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{fill, float};
use koebi_doc::ops::{self, OpError, Removal};
use koebi_doc::{Document, EditError, GroupId, KindRef, NodeId, Selection, SocketRef, Value};
use koebi_geom::Point;
use tint::{RED, drawn, ends, painted, square, tint};

/// The graph of group `id`.
fn inside(doc: &Document, id: GroupId) -> &koebi_doc::Graph {
    doc.graph_at(&[id]).expect("the group's graph")
}

/// Runs `step`, an operation of one step inside a group, then undoes and redoes it: the graph
/// before, then the one it made.
fn undone(doc: &mut Document, step: impl FnOnce(&mut Document)) {
    let (steps, before) = (doc.undo_labels().count(), doc.graph().clone());
    step(doc);
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    let after = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert!(doc.redo());
    assert_eq!(*doc.graph(), after);
}

#[test]
fn nodes_inside_a_group_are_placed_muted_shown_and_renamed_in_its_graph() {
    let (mut doc, _, _) = square();
    let (group, inner) = tint(&mut doc);
    let at = [group];
    let here = Some(Point::new(40.0, 20.0));
    undone(&mut doc, |doc| {
        assert_eq!(ops::place_nodes(doc, &at, &[(inner, here)]), Ok(1));
    });
    assert_eq!(
        inside(&doc, group).node(inner).expect("the fill").position,
        here
    );
    undone(&mut doc, |doc| {
        assert_eq!(ops::mute_nodes(doc, &at, &[inner], true), Ok(1));
    });
    assert!(
        inside(&doc, group)
            .node(inner)
            .expect("the fill")
            .is_muted()
    );
    undone(&mut doc, |doc| {
        assert_eq!(ops::show_unused(doc, &at, &[inner], true), Ok(1));
    });
    undone(&mut doc, |doc| {
        ops::rename_in(doc, &at, inner, "Shade").expect("renamed");
    });
    assert_eq!(
        inside(&doc, group).node(inner).expect("the fill").name,
        "Shade"
    );
    // Ids are the graph's: a node of the top graph with the same id stays where it was.
    let top = doc.graph().node(inner).map(|node| node.position);
    assert_ne!(top, Some(here));
}

#[test]
fn links_inside_a_group_are_made_moved_and_removed_in_its_graph_and_its_uses_follow() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let at = [group];
    let (color, opacity) = (
        SocketRef::new(inner, fill::COLOR.index()),
        SocketRef::new(inner, fill::OPACITY.index()),
    );
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    // A number of a quarter, made inside, replaces the opacity entering the group.
    let quarter = doc
        .add_node_in(group, KindRef::Static(float::KIND))
        .expect("a number");
    let value = Value::Float(0.25);
    ops::set_property_in(&mut doc, &at, quarter, float::VALUE.index(), value).expect("set");
    let mut made = None;
    undone(&mut doc, |doc| {
        let from = SocketRef::new(quarter, 0);
        made = Some(ops::link_into(doc, &at, from, opacity, 0).expect("a link"));
    });
    let made = made.expect("a link");
    assert_eq!(inside(&doc, group).links_into(opacity), [made]);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.25)]);
    // Moved to the fill's color, as a gray, in place of the color entering the group: the
    // fill takes its own opacity.
    undone(&mut doc, |doc| {
        assert_eq!(ops::move_link(doc, &at, made, color, 0), Ok(true));
    });
    assert_eq!(inside(&doc, group).links_into(color), [made]);
    let gray = LinearRgba::new(0.25, 0.25, 0.25, 1.0);
    assert_eq!(drawn(&mut evaluator, &doc), [(gray, 1.0)]);
    // Removed: the fill takes its own color too.
    undone(&mut doc, |doc| {
        assert_eq!(ops::remove_links(doc, &at, &[made]), Ok(1));
    });
    assert_eq!(inside(&doc, group).links_into(color), []);
    let own = inside(&doc, group)
        .node(inner)
        .and_then(|node| node.input(color.index));
    let Some(&Value::Color(own)) = own else {
        panic!("the fill's own color: {own:?}");
    };
    assert_eq!(drawn(&mut evaluator, &doc), [(own, 1.0)]);
}

#[test]
fn removing_nodes_inside_a_group_keeps_its_input_and_output() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let (input, output) = ends(&doc, group);
    let mut evaluator = Evaluator::new();
    undone(&mut doc, |doc| {
        let removal = ops::remove_nodes(doc, &[group], &[input, inner, output]);
        assert_eq!(
            removal,
            Ok(Removal {
                removed: 1,
                kept: 2
            })
        );
    });
    let graph = inside(&doc, group);
    assert!(graph.node(inner).is_none());
    assert!(graph.node(input).is_some() && graph.node(output).is_some());
    assert_eq!(drawn(&mut evaluator, &doc), []);
    // Only its ends asked for: nothing goes, and no step.
    let steps = doc.undo_labels().count();
    let removal = ops::remove_nodes(&mut doc, &[group], &[input, output]);
    assert_eq!(
        removal,
        Ok(Removal {
            removed: 0,
            kept: 2
        })
    );
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn nodes_inside_a_group_are_grouped_and_ungrouped_there() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let at = [group];
    let mut evaluator = Evaluator::new();
    let expected = drawn(&mut evaluator, &doc);
    let before = doc.graph().clone();
    // The new group is the document's; its use lies in the graph the nodes lay in.
    let user = ops::group_nodes(&mut doc, &at, &[inner], "Shade").expect("grouped");
    let made = match inside(&doc, group).node(user).map(koebi_doc::Node::kind) {
        Some(KindRef::Group { group, .. }) => *group,
        kind => panic!("a use inside: {kind:?}"),
    };
    assert!(doc.graph().group(made).is_some());
    assert!(inside(&doc, group).node(inner).is_none());
    assert_eq!(drawn(&mut evaluator, &doc), expected);
    assert_eq!(doc.selection().node_graph(), at);
    assert_eq!(doc.selection().nodes(), [user]);
    let grouped = doc.graph().clone();
    // Ungrouped, its nodes come back there, and the group goes.
    let put_back = ops::ungroup_nodes(&mut doc, &at, &[user]).expect("ungrouped");
    assert_eq!(put_back.len(), 1);
    assert!(inside(&doc, group).node(put_back[0]).is_some());
    assert!(doc.graph().group(made).is_none());
    assert_eq!(drawn(&mut evaluator, &doc), expected);
    assert_eq!(doc.selection().node_graph(), at);
    assert_eq!(doc.selection().nodes(), put_back);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), grouped);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
}

#[test]
fn grouping_inside_groups_defined_inside_groups_is_refused() {
    let (mut doc, _, _) = square();
    let (group, inner) = tint(&mut doc);
    let before = doc.graph().clone();
    // Only files define groups inside groups: an address of two ids leads there.
    let deeper = [group, GroupId(1)];
    assert_eq!(
        ops::group_nodes(&mut doc, &deeper, &[inner], "Deeper"),
        Err(OpError::NestedGroups(group))
    );
    assert_eq!(
        ops::ungroup_nodes(&mut doc, &deeper, &[inner]),
        Err(OpError::NestedGroups(group))
    );
    let missing = GroupId(999);
    assert_eq!(
        ops::group_nodes(&mut doc, &[missing], &[inner], "Missing"),
        Err(OpError::Edit(EditError::Group(missing)))
    );
    assert_eq!(*doc.graph(), before);
}

#[test]
fn an_address_through_a_missing_group_changes_nothing() {
    let (mut doc, _, _) = square();
    let (_, inner) = tint(&mut doc);
    let missing = GroupId(999);
    let before = doc.graph().clone();
    let refused = Err(OpError::Edit(EditError::Group(missing)));
    assert_eq!(
        ops::place_nodes(&mut doc, &[missing], &[(inner, None)]),
        refused.clone().map(|()| 0)
    );
    assert_eq!(
        ops::mute_nodes(&mut doc, &[missing], &[inner], true),
        refused.clone().map(|()| 0)
    );
    assert_eq!(
        ops::set_property_in(&mut doc, &[missing], inner, 0, Value::Float(1.0)),
        refused
    );
    assert_eq!(*doc.graph(), before);
}

#[test]
fn entering_a_use_leads_to_its_groups_graph_found_as_the_evaluator_finds_it() {
    let (mut doc, _, _) = square();
    let (outer, _) = tint(&mut doc);
    let (inner, _) = tint(&mut doc);
    let user = doc.use_group(outer).expect("a use");
    let interface = Arc::clone(&doc.graph().group(inner).expect("a group").interface);
    let inner_user = doc
        .add_node_in(
            outer,
            KindRef::Group {
                group: inner,
                interface,
            },
        )
        .expect("a use inside");
    assert_eq!(ops::entered(&doc, &[], user), Some(vec![outer]));
    // A use inside a group uses a group of the top graph: its address has one id.
    assert_eq!(ops::entered(&doc, &[outer], inner_user), Some(vec![inner]));
    // Not a use, or not there.
    let (input, _) = ends(&doc, outer);
    assert_eq!(ops::entered(&doc, &[outer], input), None);
    assert_eq!(ops::entered(&doc, &[], inner_user), None);
    assert_eq!(ops::entered(&doc, &[GroupId(999)], user), None);
}

#[test]
fn the_node_selection_names_the_graph_its_nodes_lie_in() {
    let (doc, _, _) = square();
    let node = doc.graph().nodes().next().expect("a node").id();
    let mut selection = Selection::default();
    assert_eq!(selection.node_graph(), []);
    selection.select_node(node);
    selection.set_active_node(Some(node));
    // The same graph: the nodes stay.
    selection.set_node_graph(&[]);
    assert_eq!(selection.nodes(), [node]);
    // Another graph: none of them is selected there.
    let group = GroupId(7);
    selection.set_node_graph(&[group]);
    assert_eq!(selection.node_graph(), [group]);
    assert_eq!(selection.nodes(), [] as [NodeId; 0]);
    assert_eq!(selection.active_node(), None);
}
