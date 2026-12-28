//! Equal shapes through equal placements coincide (#515): two objects of equal path data, or of
//! equal shapes through equal transforms, draw equal outlines, exactly. An object's own
//! location, rotation and scale apply in the space its Parent input gives, after the parent
//! inverse parenting keeps: two objects in equal spaces with equal parent inverses differ by
//! their own placements, exactly, which the placement panel shows; parented while their parent
//! lay at two places, they differ by those places too.

mod common;

use std::sync::Arc;

use common::{outlines, path_through, set};
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{path_object, transform, transform_geometry};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Contours, Vector};

/// A rectangle at the origin and a copy of it moved by `(120, 30)`: the document and both.
fn two_rectangles() -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(40.0, 20.0));
    let first = ops::add_shape(&mut doc, page.stack, shape).expect("a rectangle");
    let copy = ops::duplicate(&mut doc, &[first], Vector::new(120.0, 30.0)).expect("a copy");
    (doc, first, copy[0].copy)
}

/// What the first page draws, bottom first.
fn drawn(doc: &Document) -> Vec<Arc<Contours>> {
    outlines(&mut Evaluator::new(), doc)
}

/// A Transform node moving by `(50, 50)`, linked into `object`'s Parent: its space.
fn in_space(doc: &mut Document, object: NodeId) {
    let space = doc.add_node(transform::KIND).expect("a transform");
    let location = Value::Vector(Vector::new(50.0, 50.0));
    set(doc, space, transform::LOCATION.index(), location);
    let from = SocketRef::new(space, transform::TRANSFORM.index());
    let to = SocketRef::new(object, path_object::PARENT.index());
    ops::link_into(doc, &[], from, to, 0).expect("a link");
}

#[test]
fn equal_path_data_in_equal_placements_coincide_exactly() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let points = [(3.25, -7.5), (41.125, 2.0), (17.0, 33.375), (-5.5, 12.0)];
    let first = path_through(&mut doc, page.stack, &points);
    let second = path_through(&mut doc, page.stack, &points);
    for object in [first, second] {
        ops::set_location(&mut doc, object, Vector::new(70.3, -12.9)).expect("placed");
    }
    let drawn = drawn(&doc);
    assert_eq!(drawn.len(), 2);
    assert_eq!(drawn[0], drawn[1]);
}

#[test]
fn equal_spaces_move_objects_by_their_own_placements_and_equal_ones_coincide() {
    let (mut doc, first, copy) = two_rectangles();
    for object in [first, copy] {
        in_space(&mut doc, object);
    }
    // In equal spaces, the copy lies where its own location puts it: (120, 30) from the first,
    // exactly. That is the offset seen between them (#515).
    let shown = drawn(&doc);
    let moved = shown[0].transformed(Affine::translate(Vector::new(120.0, 30.0)));
    assert_eq!(*shown[1], moved);
    // Its own location made the first's: they coincide, bit for bit.
    ops::set_location(&mut doc, copy, Vector::ZERO).expect("placed");
    let shown = drawn(&doc);
    assert_eq!(shown[0], shown[1]);
}

#[test]
fn equal_transform_geometries_of_equal_shapes_coincide() {
    let (mut doc, first, copy) = two_rectangles();
    ops::set_location(&mut doc, copy, Vector::ZERO).expect("placed");
    for object in [first, copy] {
        let modifier =
            ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("a modifier");
        let turned = Affine::translate(Vector::new(50.0, 50.0)) * Affine::rotate(0.3);
        set(
            &mut doc,
            modifier,
            transform_geometry::TRANSFORM.index(),
            Value::Transform(turned),
        );
    }
    let shown = drawn(&doc);
    assert_eq!(shown[0], shown[1]);
}

#[test]
fn children_parented_while_their_parent_lay_apart_differ_by_where_it_lay() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = || Shape::Rectangle(Vector::new(10.0, 10.0));
    let frame = ops::add_shape(&mut doc, page.stack, square()).expect("a frame");
    let [first, second] =
        [0, 1].map(|_| ops::add_shape(&mut doc, page.stack, square()).expect("a child"));
    ops::set_location(&mut doc, frame, Vector::new(10.0, 0.0)).expect("placed");
    ops::parent(&mut doc, first, frame).expect("parented");
    ops::set_location(&mut doc, frame, Vector::new(40.0, 0.0)).expect("moved");
    ops::parent(&mut doc, second, frame).expect("parented");
    for child in [first, second] {
        ops::set_location(&mut doc, child, Vector::new(5.0, 5.0)).expect("placed");
    }
    // Equal spaces and locations, but each keeps where the frame lay when parented: 30 apart.
    let offset = |doc: &Document| {
        let [a, b] = [first, second].map(|child| common::drawn(doc, child).expect("drawn"));
        (a.min.x - b.min.x, a.min.y - b.min.y, a.max.x - b.max.x)
    };
    assert_eq!(offset(&doc), (30.0, 0.0, 30.0));
    // Their parent inverses cleared, equal, they coincide.
    for child in [first, second] {
        ops::clear_parent(&mut doc, child, ops::ClearParent::Inverse).expect("cleared");
    }
    assert_eq!(offset(&doc), (0.0, 0.0, 0.0));
}
