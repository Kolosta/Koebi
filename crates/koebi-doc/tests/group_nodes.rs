//! Grouping nodes and ungrouping them (`ops::group_nodes`, `ops::ungroup_nodes`, ADR 0036):
//! the document draws the same after each as before, each is one step whose undo gives the
//! document back, and what holds objects stays out of groups.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Program};
use koebi_doc::kinds::{along_path, color, fill, path_object, transform_geometry};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::{Document, Edit, KindRef, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Point, Vector};

const GREEN: LinearRgba = LinearRgba::new(0.0, 1.0, 0.0, 1.0);

/// A page with a 10 by 10 square, filled and stroked, its fill's color from a Color node: the
/// document, the page's stack, the square, its fill, its stroke and the Color node.
fn square() -> (Document, NodeId, NodeId, NodeId, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .expect("a square");
    let fill = paints(&doc, object)[0];
    let stroke = ops::add_stroke(&mut doc, object).expect("a stroke");
    let source = doc.add_node(color::KIND).expect("a color");
    doc.apply(Edit::SetInput {
        node: source,
        index: color::COLOR.index(),
        value: Value::Color(LinearRgba::new(0.2, 0.4, 0.6, 1.0)),
    })
    .expect("set");
    doc.link(
        SocketRef::new(source, 0),
        SocketRef::new(fill, fill::COLOR.index()),
    )
    .expect("a link");
    doc.reset_history();
    (doc, page.stack, object, fill, stroke, source)
}

/// The nodes linked into `object`'s paints, in order.
fn paints(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    graph
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))
        .iter()
        .filter_map(|id| graph.link_of(*id))
        .map(|link| link.from.node)
        .collect()
}

fn programs(doc: &Document) -> Vec<Arc<Program>> {
    Evaluator::new().programs(doc).to_vec()
}

/// The uses of node groups in `doc`'s graph.
fn uses(doc: &Document) -> Vec<NodeId> {
    doc.graph()
        .nodes()
        .filter(|node| matches!(node.kind(), KindRef::Group { .. }))
        .map(koebi_doc::Node::id)
        .collect()
}

#[test]
fn grouping_and_ungrouping_paints_keeps_what_the_document_draws() {
    let (mut doc, _, object, fill, stroke, source) = square();
    let before = doc.graph().clone();
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[fill, stroke], "Paints").expect("grouped");
    assert_eq!(doc.undo_labels().last(), Some("Group Nodes"));
    // The use takes their place in the stack, and the Color node feeds it.
    assert_eq!(paints(&doc, object), [user, user]);
    assert!(doc.graph().node(fill).is_none() && doc.graph().node(stroke).is_none());
    assert_eq!(
        doc.graph()
            .link_of(doc.graph().links_into(SocketRef::new(user, 0))[0])
            .expect("a link")
            .from,
        SocketRef::new(source, 0)
    );
    assert_eq!(doc.selection().nodes(), [user]);
    assert_eq!(doc.selection().active_node(), Some(user));
    assert_eq!(programs(&doc), drawn);
    let grouped = doc.graph().clone();
    let put_back = ops::ungroup_nodes(&mut doc, &[user]).expect("ungrouped");
    assert_eq!(doc.undo_labels().last(), Some("Ungroup Nodes"));
    assert_eq!(put_back.len(), 2);
    assert_eq!(paints(&doc, object), put_back);
    assert_eq!(doc.graph().groups().count(), 0);
    assert_eq!(programs(&doc), drawn);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), grouped);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn grouping_a_modifier_keeps_its_geometry_and_conversions() {
    let (mut doc, _, object, _, _, _) = square();
    let modifier = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    doc.apply(Edit::SetInput {
        node: modifier,
        index: transform_geometry::TRANSFORM.index(),
        value: Value::Transform(Affine::translate(Vector::new(3.0, 1.0))),
    })
    .expect("set");
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[modifier], "Moved").expect("grouped");
    assert_eq!(programs(&doc), drawn);
    ops::ungroup_nodes(&mut doc, &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
}

/// An Along Path follows its object's own path: the object feeds it, so it stays with the
/// object, as a stack does (the scopes' tests cover one inside a group).
#[test]
fn an_along_path_its_object_feeds_stays_out_of_groups() {
    let (mut doc, stack, object, _, _, _) = square();
    let motif =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).expect("a motif");
    let copies = ops::add_modifier(&mut doc, object, along_path::KIND).expect("added");
    ops::set_copied(&mut doc, copies, Some(motif)).expect("copied");
    assert!(!ops::can_group(doc.graph(), copies));
    assert_eq!(
        ops::group_nodes(&mut doc, &[copies], "Copies"),
        Err(OpError::NothingToGroup)
    );
}

#[test]
fn what_holds_objects_stays_out_of_groups() {
    let (mut doc, stack, object, fill, _, _) = square();
    let page = doc
        .graph()
        .nodes()
        .find(|node| node.kind().id() == koebi_doc::kinds::page::KIND.id)
        .map(koebi_doc::Node::id)
        .expect("a page");
    let before = doc.graph().clone();
    // The object, the stack it lies in and the page: nothing to group.
    assert_eq!(
        ops::group_nodes(&mut doc, &[object, stack, page], "None"),
        Err(OpError::NothingToGroup)
    );
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), 0);
    // With a fill among them, the fill goes alone.
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[object, fill], "Fill").expect("grouped");
    assert!(doc.graph().node(object).is_some());
    let group = match doc.graph().node(user).expect("the use").kind() {
        KindRef::Group { group, .. } => *group,
        _ => unreachable!("a use"),
    };
    assert_eq!(
        doc.graph()
            .group(group)
            .expect("the group")
            .graph
            .nodes()
            .count(),
        2 + 1
    );
    assert_eq!(programs(&doc), drawn);
    assert_eq!(
        ops::group_nodes(&mut doc, &[NodeId(u64::MAX)], "None"),
        Err(OpError::NoNode(NodeId(u64::MAX)))
    );
}

#[test]
fn an_input_the_use_leaves_unlinked_gives_its_value_back_when_ungrouped() {
    let (mut doc, _, _, fill, _, source) = square();
    let user = ops::group_nodes(&mut doc, &[fill], "Fill").expect("grouped");
    // The color enters by a link; unlinked, the use's own value goes in.
    let link = doc.graph().links_into(SocketRef::new(user, 0))[0];
    doc.apply(Edit::Unlink(link)).expect("unlinked");
    doc.apply(Edit::SetInput {
        node: user,
        index: 0,
        value: Value::Color(GREEN),
    })
    .expect("set");
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[user]).expect("ungrouped");
    let copy = put_back[0];
    assert_eq!(
        doc.graph()
            .node(copy)
            .expect("the fill")
            .input(fill::COLOR.index()),
        Some(&Value::Color(GREEN))
    );
    assert!(doc.graph().node(source).is_some());
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn a_group_used_twice_stays_until_its_last_use_is_ungrouped() {
    let (mut doc, stack, object, fill, _, _) = square();
    let other =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(3.0, 3.0))).expect("a square");
    let other_fill = paints(&doc, other)[0];
    let user = ops::group_nodes(&mut doc, &[fill], "Fill").expect("grouped");
    let group = match doc.graph().node(user).expect("the use").kind() {
        KindRef::Group { group, .. } => *group,
        _ => unreachable!("a use"),
    };
    // A second use paints the other square, fed by the same color.
    let second = doc.use_group(group).expect("a use");
    let from = doc
        .graph()
        .link_of(doc.graph().links_into(SocketRef::new(user, 0))[0])
        .expect("a link")
        .from;
    doc.link(from, SocketRef::new(second, 0)).expect("a link");
    doc.apply(Edit::RemoveNode(other_fill)).expect("removed");
    doc.link(
        SocketRef::new(second, 0),
        SocketRef::new(other, path_object::PAINTS.index()),
    )
    .expect("a link");
    let drawn = programs(&doc);
    ops::ungroup_nodes(&mut doc, &[user]).expect("ungrouped");
    assert!(doc.graph().group(group).is_some());
    assert_eq!(uses(&doc), [second]);
    ops::ungroup_nodes(&mut doc, &[second]).expect("ungrouped");
    assert!(doc.graph().group(group).is_none());
    assert_eq!(programs(&doc), drawn);
    assert_eq!(paints(&doc, object).len(), 2);
}

#[test]
fn grouped_nodes_keep_their_places_and_the_use_lies_at_their_center() {
    let (mut doc, _, _, fill, stroke, _) = square();
    ops::place_nodes(
        &mut doc,
        &[
            (fill, Some(Point::new(0.0, 0.0))),
            (stroke, Some(Point::new(100.0, 40.0))),
        ],
    )
    .expect("placed");
    let user = ops::group_nodes(&mut doc, &[fill, stroke], "Paints").expect("grouped");
    let graph = doc.graph();
    assert_eq!(
        graph.node(user).expect("the use").position,
        Some(Point::new(50.0, 20.0))
    );
    let KindRef::Group { group, .. } = graph.node(user).expect("the use").kind() else {
        unreachable!("a use");
    };
    let inside = &graph.group(*group).expect("the group").graph;
    let mut places: Vec<Option<Point>> = inside.nodes().map(|node| node.position).collect();
    places.sort_by(|a, b| {
        a.map(|p| (p.x, p.y))
            .partial_cmp(&b.map(|p| (p.x, p.y)))
            .expect("finite")
    });
    assert_eq!(
        places,
        [
            Some(Point::new(-240.0, 20.0)),
            Some(Point::new(0.0, 0.0)),
            Some(Point::new(100.0, 40.0)),
            Some(Point::new(340.0, 20.0)),
        ]
    );
    // Put back around the use's place.
    let put_back = ops::ungroup_nodes(&mut doc, &[user]).expect("ungrouped");
    let places: Vec<Option<Point>> = (put_back.iter())
        .map(|&node| doc.graph().node(node).expect("a node").position)
        .collect();
    assert_eq!(
        places,
        [Some(Point::new(0.0, 0.0)), Some(Point::new(100.0, 40.0))]
    );
}
