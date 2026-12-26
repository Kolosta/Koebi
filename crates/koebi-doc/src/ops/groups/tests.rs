//! Grouping and ungrouping what only a file holds: groups defined inside groups, a group using
//! itself, several Group Input nodes, and graphs inside them.

use std::sync::Arc;

use crate::Document;
use crate::eval::Evaluator;
use crate::graph::{GroupId, Interface, KindRef, NodeId, SocketRef};
use crate::kinds::{fill, float, path_object};
use crate::ops::{self, OpError, Shape};

/// A square whose fill's opacity a Float node gives, the fill grouped: the document, the
/// fill's use and its group.
fn grouped_fill() -> (Document, NodeId, GroupId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(koebi_geom::Vector::new(10.0, 10.0)),
    )
    .expect("a square");
    let graph = doc.graph();
    let paint = graph.links_into(SocketRef::new(object, path_object::PAINTS.index()))[0];
    let fill = graph.link_of(paint).expect("a link").from.node;
    assert_eq!(
        graph.node(fill).map(|node| node.kind().id()),
        Some(fill::KIND.id)
    );
    let level = doc.add_node(float::KIND).expect("a float");
    let opacity = SocketRef::new(fill, fill::OPACITY.index());
    doc.link(SocketRef::new(level, 0), opacity).expect("a link");
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let KindRef::Group { group: id, .. } = *doc.graph().node(user).expect("the use").kind() else {
        unreachable!("a use");
    };
    (doc, user, id)
}

/// Asserts that ungrouping `user` fails with `error` and changes nothing.
fn assert_not_ungrouped(doc: &mut Document, user: NodeId, error: &OpError) {
    let before = doc.graph().clone();
    let steps = doc.undo_labels().count();
    assert_eq!(ops::ungroup_nodes(doc, &[], &[user]).as_ref(), Err(error));
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn a_group_defining_groups_of_its_own_is_not_ungrouped() {
    let (mut doc, user, id) = grouped_fill();
    (doc.graph_mut().group_mut(id).expect("the group").graph)
        .add_group("Inner", Interface::default());
    assert_not_ungrouped(&mut doc, user, &OpError::NestedGroups(id));
}

/// Inside a group defining groups of its own, or deeper, the nodes moved could find other
/// groups: nothing is grouped nor ungrouped there.
#[test]
fn nothing_is_grouped_nor_ungrouped_inside_a_group_defining_groups() {
    let (mut doc, _, id) = grouped_fill();
    let graph = &mut doc.graph_mut().group_mut(id).expect("the group").graph;
    let inner = graph.add_group("Inner", Interface::default());
    let fill = (graph.nodes())
        .find(|node| node.kind().id() == fill::KIND.id)
        .map(crate::Node::id)
        .expect("the fill");
    let ends: Vec<NodeId> = (graph.group(inner).expect("inner").graph.nodes())
        .map(crate::Node::id)
        .collect();
    let (before, steps) = (doc.graph().clone(), doc.undo_labels().count());
    let refused = Err(OpError::NestedGroups(id));
    assert_eq!(ops::group_nodes(&mut doc, &[id], &[fill], "Fill"), refused);
    assert_eq!(
        ops::ungroup_nodes(&mut doc, &[id], &[fill]).map(|_| fill),
        refused
    );
    let deeper = [id, inner];
    assert_eq!(ops::group_nodes(&mut doc, &deeper, &ends, "Ends"), refused);
    assert_eq!(
        ops::ungroup_nodes(&mut doc, &deeper, &ends).map(|_| fill),
        refused
    );
    // An address through a missing group says which.
    let missing = GroupId(999);
    assert_eq!(
        ops::group_nodes(&mut doc, &[id, missing], &[fill], "Fill"),
        Err(OpError::Edit(crate::EditError::Group(missing)))
    );
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

/// Inside itself, a use of a group gives nothing; put back, it would evaluate.
#[test]
fn a_group_using_itself_is_not_ungrouped() {
    let (mut doc, user, id) = grouped_fill();
    let group = doc.graph_mut().group_mut(id).expect("the group");
    let interface = Arc::clone(&group.interface);
    let itself = (group.graph).new_node(
        KindRef::Group {
            group: id,
            interface,
        },
        "Fill",
    );
    assert!(group.graph.insert_node(itself));
    assert_not_ungrouped(&mut doc, user, &OpError::Inexact);
}

/// Each Group Input gives the use's inputs, as evaluation reads them.
#[test]
fn every_group_input_gives_the_uses_inputs() {
    let (mut doc, user, id) = grouped_fill();
    let group = doc.graph_mut().group_mut(id).expect("the group");
    let interface = Arc::clone(&group.interface);
    let inner = &mut group.graph;
    let second = inner.new_node(KindRef::GroupInput(interface), "");
    let second = {
        let id = second.id();
        assert!(inner.insert_node(second));
        id
    };
    // The opacity comes from the second Group Input.
    let painting = (inner.nodes())
        .find(|node| node.kind().id() == fill::KIND.id)
        .map(crate::Node::id)
        .expect("the fill");
    let opacity = SocketRef::new(painting, fill::OPACITY.index());
    let link = inner.links_into(opacity)[0];
    let index = inner.unlink(link).expect("unlinked").from.index;
    (inner.link(SocketRef::new(second, index), opacity)).expect("a link");
    let drawn = Evaluator::new().programs(&doc).to_vec();
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(Evaluator::new().programs(&doc).to_vec(), drawn);
    let graph = doc.graph();
    let into = graph.links_into(SocketRef::new(put_back[0], fill::OPACITY.index()));
    let from = graph.link_of(into[0]).expect("a link").from.node;
    assert_eq!(
        graph.node(from).map(|node| node.kind().id()),
        Some(float::KIND.id)
    );
}
