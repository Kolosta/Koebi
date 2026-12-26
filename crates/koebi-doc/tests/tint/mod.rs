//! What the node group tests share: a square painted by a fill, a Tint group painting a fill of
//! the color and opacity entering it, a use of it in the fill's place, and what the page draws.

#![allow(
    dead_code,
    reason = "each test binary uses its own part of these helpers"
)]

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, Step};
use koebi_doc::kinds::{color, fill, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    Document, Edit, GroupId, GroupSocket, Interface, KindRef, NodeId, Quantity, SocketRef,
    SocketType, Value,
};
use koebi_geom::Vector;

pub(crate) const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);

pub(crate) fn socket(name: &str, ty: SocketType) -> GroupSocket {
    GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    }
}

/// A page with a 10 by 10 square: the document, the square and its fill.
pub(crate) fn square() -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .expect("a square");
    let link = doc
        .graph()
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))[0];
    let fill = doc.graph().link_of(link).expect("a link").from.node;
    doc.reset_history();
    (doc, object, fill)
}

/// The Group Input and Group Output nodes of group `id`.
pub(crate) fn ends(doc: &Document, id: GroupId) -> (NodeId, NodeId) {
    let graph = &doc.graph().group(id).expect("the group").graph;
    let find = |is_input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .expect("an end")
    };
    (find(true), find(false))
}

/// A group painting a fill of the color entering it, and of the opacity entering it: its id and
/// the fill inside.
pub(crate) fn tint(doc: &mut Document) -> (GroupId, NodeId) {
    let interface = Interface {
        inputs: vec![
            socket("Color", SocketType::Color),
            socket("Opacity", SocketType::Float),
        ],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let id = doc.add_group("Tint", interface).expect("a group");
    let (input, output) = ends(doc, id);
    let inner = doc
        .add_node_in(&[id], KindRef::Static(fill::KIND))
        .expect("a fill");
    let links = [
        (
            SocketRef::new(input, 0),
            SocketRef::new(inner, fill::COLOR.index()),
        ),
        (
            SocketRef::new(input, 1),
            SocketRef::new(inner, fill::OPACITY.index()),
        ),
        (
            SocketRef::new(inner, fill::PAINT.index()),
            SocketRef::new(output, 0),
        ),
    ];
    for (from, to) in links {
        doc.link_in(&[id], from, to).expect("a link");
    }
    (id, inner)
}

/// The square's fill replaced by a use of `group`, fed by a Color node of `color`, its opacity
/// set to `opacity`: the use and the Color node.
pub(crate) fn painted(
    doc: &mut Document,
    (object, paint): (NodeId, NodeId),
    group: GroupId,
) -> (NodeId, NodeId) {
    let source = doc.add_node(color::KIND).expect("a color");
    doc.apply(Edit::SetInput {
        node: source,
        index: color::COLOR.index(),
        value: Value::Color(RED),
    })
    .expect("set");
    let user = doc.use_group(group).expect("a use");
    doc.link(SocketRef::new(source, 0), SocketRef::new(user, 0))
        .expect("a link");
    doc.apply(Edit::SetInput {
        node: user,
        index: 1,
        value: Value::Float(0.5),
    })
    .expect("set");
    doc.apply(Edit::RemoveNode(paint)).expect("removed");
    doc.link(
        SocketRef::new(user, 0),
        SocketRef::new(object, path_object::PAINTS.index()),
    )
    .expect("a link");
    (user, source)
}

/// What the first page draws, from `evaluator` kept across edits, as a fresh one draws it.
pub(crate) fn drawn(evaluator: &mut Evaluator, doc: &Document) -> Vec<(LinearRgba, f64)> {
    let draws = |programs: &[Arc<koebi_doc::eval::Program>]| -> Vec<(LinearRgba, f64)> {
        programs
            .iter()
            .flat_map(|program| program.steps())
            .filter_map(|step| match step {
                Step::Draw(Draw { color, opacity, .. }) => Some((*color, *opacity)),
                _ => None,
            })
            .collect()
    };
    let kept = draws(evaluator.programs(doc));
    assert_eq!(kept, draws(Evaluator::new().programs(doc)));
    kept
}
