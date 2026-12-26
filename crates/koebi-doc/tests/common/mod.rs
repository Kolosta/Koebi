//! What the integration tests share: documents of open paths and motifs, Along Paths copying
//! them, and what their pages draw; and the documents of the tests of grouping nodes
//! ([`grouping`]).

#![allow(
    dead_code,
    reason = "each test binary uses its own part of these helpers"
)]

pub(crate) mod grouping;

use std::sync::Arc;

use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::kinds::{along_path, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{AlongDistribution, Document, NodeId, SocketRef, SocketValue, Value};
use koebi_geom::{Anchor, Path, Point, Rect, Subpath, Vector};

/// A document of one page and its stack.
pub(crate) fn document() -> (Document, NodeId) {
    let (doc, page) = ops::new_document().expect("a document");
    (doc, page.stack)
}

/// An open path through `points`, in its object's space.
pub(crate) fn polyline(points: &[(f64, f64)]) -> Path {
    Path {
        subpaths: vec![Subpath {
            anchors: (points.iter())
                .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
                .collect(),
            closed: false,
            ..Subpath::default()
        }],
    }
}

/// A path object along `points`, on top of `stack`.
pub(crate) fn path_through(doc: &mut Document, stack: NodeId, points: &[(f64, f64)]) -> NodeId {
    let shape = Shape::Path(polyline(points));
    ops::add_shape(doc, stack, shape).expect("a path")
}

/// A rectangle `size` wide centered at `at`, on top of `stack`: copied, it lies about each
/// place it is copied to.
pub(crate) fn motif(doc: &mut Document, stack: NodeId, size: Vector, at: Vector) -> NodeId {
    let object = ops::add_shape(doc, stack, Shape::Rectangle(size)).expect("a shape");
    ops::set_location(doc, object, at).expect("placed");
    object
}

/// An Along Path on `object` copying `content`, `count` copies along each subpath.
pub(crate) fn along(doc: &mut Document, object: NodeId, content: NodeId, count: i64) -> NodeId {
    let copies = ops::add_modifier(doc, object, along_path::KIND).expect("an along path");
    ops::set_copied(doc, copies, Some(content)).expect("copied");
    set(doc, copies, along_path::COUNT.index(), Value::Int(count));
    copies
}

/// The modifiers of `object`, in the order they apply.
pub(crate) fn modifiers(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    ops::modifiers_into(doc, object, &mut out);
    out
}

/// Sets input `input` of `node`.
pub(crate) fn set(doc: &mut Document, node: NodeId, input: usize, value: Value) {
    ops::set_property(doc, node, input, value).expect("set");
}

/// Sets how Along Path `copies` spreads its groups.
pub(crate) fn distribute(doc: &mut Document, copies: NodeId, how: AlongDistribution) {
    set(
        doc,
        copies,
        along_path::DISTRIBUTION.index(),
        how.into_value(),
    );
}

/// What `object` draws in the world, its bounds.
pub(crate) fn drawn(doc: &Document, object: NodeId) -> Option<Rect> {
    Evaluator::new().bounds(doc, object)
}

/// The rectangle from `(x0, y0)` to `(x1, y1)`.
pub(crate) fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect::new(Point::new(x0, y0), Point::new(x1, y1))
}

/// Whether `a` is `b` within `tolerance`.
pub(crate) fn near(a: Option<Rect>, b: Rect, tolerance: f64) -> bool {
    a.is_some_and(|a| {
        (a.min.x - b.min.x).abs() <= tolerance
            && (a.min.y - b.min.y).abs() <= tolerance
            && (a.max.x - b.max.x).abs() <= tolerance
            && (a.max.y - b.max.y).abs() <= tolerance
    })
}

/// The node output feeding input `input`.
pub(crate) fn feeding(doc: &Document, input: SocketRef) -> Option<SocketRef> {
    let id = doc.graph().links_into(input).first()?;
    doc.graph().link_of(*id).map(|link| link.from)
}

/// Path object `object`'s geometry in its own space.
pub(crate) fn local_geometry(object: NodeId) -> SocketRef {
    SocketRef::new(object, path_object::LOCAL_GEOMETRY.index())
}

/// Path object `object`'s own layer, as an instance shows it.
pub(crate) fn local_layer(object: NodeId) -> SocketRef {
    SocketRef::new(object, path_object::LOCAL_LAYER.index())
}

/// The outlines `evaluator` draws for `doc`'s first page, bottom first.
pub(crate) fn outlines(
    evaluator: &mut Evaluator,
    doc: &Document,
) -> Vec<Arc<koebi_geom::Contours>> {
    let program = Arc::clone(&evaluator.programs(doc)[0]);
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(Arc::clone(&draw.outline)),
            _ => None,
        })
        .collect()
}

/// How many outlines `doc`'s first page draws.
pub(crate) fn draws(doc: &Document) -> usize {
    outlines(&mut Evaluator::new(), doc).len()
}
