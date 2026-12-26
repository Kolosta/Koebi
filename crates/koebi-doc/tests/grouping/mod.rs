//! What the tests of grouping and ungrouping nodes share: a square filled and stroked, its
//! fill's color from a Color node, and what tells the document's state.

#![allow(
    dead_code,
    reason = "each test binary uses its own part of these helpers"
)]

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Program};
use koebi_doc::kinds::{color, fill, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, Edit, GroupId, KindRef, LinkStatus, NodeId, SocketRef, Value};
use koebi_geom::Vector;

/// The square's fill color, which the Color node gives.
pub(crate) const BLUE: LinearRgba = LinearRgba::new(0.2, 0.4, 0.6, 1.0);

/// A page with a 10 by 10 square, filled and stroked, its fill's color from a Color node: the
/// document, the page's stack, the square, its fill, its stroke and the Color node. The history
/// starts there.
pub(crate) fn square() -> (Document, NodeId, NodeId, NodeId, NodeId, NodeId) {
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
    set(&mut doc, source, color::COLOR.index(), Value::Color(BLUE));
    link(&mut doc, (source, 0), (fill, fill::COLOR.index()));
    doc.reset_history();
    (doc, page.stack, object, fill, stroke, source)
}

/// The nodes linked into `object`'s paints, in order.
pub(crate) fn paints(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    graph
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))
        .iter()
        .filter_map(|id| graph.link_of(*id))
        .map(|link| link.from.node)
        .collect()
}

/// What the document draws.
pub(crate) fn programs(doc: &Document) -> Vec<Arc<Program>> {
    Evaluator::new().programs(doc).to_vec()
}

/// The uses of node groups in `doc`'s graph.
pub(crate) fn uses(doc: &Document) -> Vec<NodeId> {
    doc.graph()
        .nodes()
        .filter(|node| matches!(node.kind(), KindRef::Group { .. }))
        .map(koebi_doc::Node::id)
        .collect()
}

/// The group `user` uses.
pub(crate) fn group_of(doc: &Document, user: NodeId) -> GroupId {
    match doc.graph().node(user).expect("the use").kind() {
        KindRef::Group { group, .. } => *group,
        _ => unreachable!("a use"),
    }
}

/// Sets input `index` of `node` to `value`.
pub(crate) fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("set");
}

/// Links output `from` to input `to` of the top graph.
pub(crate) fn link(doc: &mut Document, from: (NodeId, usize), to: (NodeId, usize)) {
    doc.link(SocketRef::new(from.0, from.1), SocketRef::new(to.0, to.1))
        .expect("a link");
}

/// The source and status of the link into input `to` of the top graph, if one enters it.
pub(crate) fn entering(doc: &Document, to: (NodeId, usize)) -> Option<(SocketRef, LinkStatus)> {
    let graph = doc.graph();
    let link = *graph.links_into(SocketRef::new(to.0, to.1)).first()?;
    Some((graph.link_of(link)?.from, graph.status(link)?))
}
