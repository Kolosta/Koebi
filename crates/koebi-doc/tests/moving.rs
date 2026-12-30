//! The nodes that move geometry (#514): Transform geometry by values of its own then by its
//! transform, Translate, Rotate and Scale geometry by theirs, each turning and scaling about its
//! pivot. Each moves its geometry, in its object's space, by the affine its values make, which
//! tests make again from `koebi_geom` products; muted, each gives its geometry.

mod common;

use common::{outlines, set};
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    float, path_object, rotate_geometry, scale_geometry, transform, transform_geometry,
    translate_geometry,
};
use koebi_doc::ops::{self, Apply, Shape};
use koebi_doc::{Document, Edit, NodeId, NodeKind, SocketRef, Value, transforms};
use koebi_geom::{Affine, Contour, Contours, Point, Segment, Transform, Vector};

/// A document with a 40 × 20 rectangle placed at (30, 15), turned and scaled, its geometry
/// moved by a node of `kind` set by `values`: the document, the object and the node.
fn moved_by(kind: &'static NodeKind, values: &[(usize, Value)]) -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(40.0, 20.0));
    let object = ops::add_shape(&mut doc, page.stack, shape).expect("a rectangle");
    ops::set_location(&mut doc, object, Vector::new(30.0, 15.0)).expect("placed");
    set(
        &mut doc,
        object,
        path_object::ROTATION.index(),
        Value::Float(0.2),
    );
    let scale = Value::Vector(Vector::new(1.5, 1.0));
    set(&mut doc, object, path_object::SCALE.index(), scale);
    let into = SocketRef::new(object, path_object::GEOMETRY.index());
    let link = doc.graph().links_into(into)[0];
    let source = doc.graph().link_of(link).expect("a link").from;
    doc.apply(Edit::Unlink(link)).expect("unlinked");
    let node = doc.add_node(kind).expect("a node");
    doc.link(source, SocketRef::new(node, 0)).expect("linked");
    doc.link(SocketRef::new(node, 0), into).expect("linked");
    for (index, value) in values {
        set(&mut doc, node, *index, value.clone());
    }
    (doc, object, node)
}

/// The point each segment of `contours` starts at, in order.
fn starts(contours: &Contours) -> Vec<Point> {
    (contours.contours().iter())
        .flat_map(Contour::segments)
        .map(Segment::start)
        .collect()
}

/// Whether `a` and `b` are the same points, in order, within `tolerance`.
fn near(a: &[Point], b: &[Point], tolerance: f64) -> bool {
    a.len() == b.len()
        && (a.iter().zip(b)).all(|(p, q)| (p.x - q.x).abs().max((p.y - q.y).abs()) <= tolerance)
}

/// The points the only object of `doc` draws its outline through, in the world.
fn drawn(doc: &Document) -> Vec<Point> {
    let outlines = outlines(&mut Evaluator::new(), doc);
    assert_eq!(outlines.len(), 1);
    starts(&outlines[0])
}

/// What `object` of `doc` would draw through were its geometry moved by `affine`: its own
/// geometry's points moved in its space, then placed in the world.
fn expected(doc: &Document, object: NodeId, unmoved: &[Point], affine: Affine) -> Vec<Point> {
    let world = transforms::world(doc.graph(), object);
    let local = world.inverse().expect("a placement that undoes");
    (unmoved.iter())
        .map(|&point| world * affine * local * point)
        .collect()
}

/// The points a document of `moved_by` draws with its node muted: its geometry unmoved.
fn unmoved(doc: &mut Document, node: NodeId) -> Vec<Point> {
    assert_eq!(ops::mute_nodes(doc, &[], &[node], true), Ok(1));
    let points = drawn(doc);
    assert!(doc.undo(), "unmuted");
    points
}

fn vector(x: f64, y: f64) -> Value {
    Value::Vector(Vector::new(x, y))
}

#[test]
fn each_node_moves_its_geometry_by_the_affine_its_values_make_about_its_pivot() {
    let about = |pivot: Vector, middle: Affine| {
        Affine::translate(pivot) * middle * Affine::translate(-pivot)
    };
    let cases = [
        (
            transform_geometry::KIND,
            vec![
                (transform_geometry::TRANSLATION.index(), vector(10.0, -5.0)),
                (transform_geometry::ROTATION.index(), Value::Float(0.3)),
                (transform_geometry::SCALE.index(), vector(2.0, 0.5)),
                (transform_geometry::PIVOT.index(), vector(5.0, 5.0)),
                (
                    transform_geometry::TRANSFORM.index(),
                    Value::Transform(Affine::translate(Vector::new(1.0, 2.0))),
                ),
            ],
            // Its transform after its own values, which scale and turn about the pivot.
            Affine::translate(Vector::new(1.0, 2.0))
                * Affine::translate(Vector::new(10.0, -5.0))
                * about(
                    Vector::new(5.0, 5.0),
                    Affine::rotate(0.3) * Affine::scale(2.0, 0.5),
                ),
        ),
        (
            translate_geometry::KIND,
            vec![(translate_geometry::TRANSLATION.index(), vector(7.0, 3.0))],
            Affine::translate(Vector::new(7.0, 3.0)),
        ),
        (
            rotate_geometry::KIND,
            vec![
                (rotate_geometry::ANGLE.index(), Value::Float(0.6)),
                (rotate_geometry::PIVOT.index(), vector(10.0, 0.0)),
            ],
            about(Vector::new(10.0, 0.0), Affine::rotate(0.6)),
        ),
        (
            scale_geometry::KIND,
            vec![
                (scale_geometry::SCALE.index(), vector(3.0, -1.0)),
                (scale_geometry::PIVOT.index(), vector(0.0, 4.0)),
            ],
            about(Vector::new(0.0, 4.0), Affine::scale(3.0, -1.0)),
        ),
    ];
    for (kind, values, affine) in cases {
        let (mut doc, object, node) = moved_by(kind, &values);
        let still = unmoved(&mut doc, node);
        let wanted = expected(&doc, object, &still, affine);
        let points = drawn(&doc);
        assert!(
            near(&points, &wanted, 1e-9),
            "{}: {points:?} {wanted:?}",
            kind.id
        );
        // Its values unset, it moves nothing.
        let (mut doc, _, node) = moved_by(kind, &[]);
        let points = drawn(&doc);
        assert!(near(&points, &unmoved(&mut doc, node), 1e-9), "{}", kind.id);
    }
}

#[test]
fn values_of_its_own_and_the_same_transform_linked_move_alike() {
    let own = Transform {
        location: Vector::new(-6.0, 12.0),
        rotation: -0.8,
        scale: Vector::new(0.5, 2.5),
    };
    let values = [
        (
            transform_geometry::TRANSLATION.index(),
            Value::Vector(own.location),
        ),
        (
            transform_geometry::ROTATION.index(),
            Value::Float(own.rotation),
        ),
        (transform_geometry::SCALE.index(), Value::Vector(own.scale)),
    ];
    let (by_values, _, _) = moved_by(transform_geometry::KIND, &values);
    // A Transform value of the same location, rotation and scale, linked into its transform.
    let (mut by_link, _, node) = moved_by(transform_geometry::KIND, &[]);
    let value = by_link.add_node(transform::KIND).expect("a Transform");
    set(
        &mut by_link,
        value,
        transform::LOCATION.index(),
        Value::Vector(own.location),
    );
    set(
        &mut by_link,
        value,
        transform::ROTATION.index(),
        Value::Float(own.rotation),
    );
    set(
        &mut by_link,
        value,
        transform::SCALE.index(),
        Value::Vector(own.scale),
    );
    let from = SocketRef::new(value, transform::TRANSFORM.index());
    let into = SocketRef::new(node, transform_geometry::TRANSFORM.index());
    by_link.link(from, into).expect("linked");
    assert!(near(&drawn(&by_values), &drawn(&by_link), 1e-9));
    // About a pivot, as the same placement about it set as its transform.
    let pivot = Vector::new(3.0, -4.0);
    let mut values = values.to_vec();
    values.push((transform_geometry::PIVOT.index(), Value::Vector(pivot)));
    let (by_values, _, _) = moved_by(transform_geometry::KIND, &values);
    let matrix = [(
        transform_geometry::TRANSFORM.index(),
        Value::Transform(own.about(pivot)),
    )];
    let (by_matrix, _, _) = moved_by(transform_geometry::KIND, &matrix);
    assert!(near(&drawn(&by_values), &drawn(&by_matrix), 1e-9));
}

/// What Transform geometry `node` holds in its own values and its transform.
fn held(doc: &Document, node: NodeId) -> [Value; 5] {
    use transform_geometry::{PIVOT, ROTATION, SCALE, TRANSFORM, TRANSLATION};
    let node = doc.graph().node(node).expect("a node");
    [
        TRANSLATION.index(),
        ROTATION.index(),
        SCALE.index(),
        PIVOT.index(),
        TRANSFORM.index(),
    ]
    .map(|input| node.input(input).cloned().expect("a value"))
}

/// Whether `value` holds `numbers`, within a hair.
fn holds(value: &Value, numbers: &[f64]) -> bool {
    let found = match value {
        Value::Float(number) => vec![*number],
        Value::Vector(vector) => vec![vector.x, vector.y],
        Value::Transform(affine) => affine.coefficients.to_vec(),
        _ => return false,
    };
    found.len() == numbers.len() && (found.iter().zip(numbers)).all(|(a, b)| (a - b).abs() < 1e-9)
}

#[test]
fn applying_a_transform_writes_it_in_the_values_a_transform_geometry_shows() {
    // A rectangle cannot take a turn: a Transform geometry after it does.
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(20.0, 10.0));
    let object = ops::add_shape(&mut doc, page.stack, shape).expect("a rectangle");
    let place = |doc: &mut Document, location: (f64, f64), rotation: f64, scale: (f64, f64)| {
        ops::set_location(doc, object, Vector::new(location.0, location.1)).expect("placed");
        set(
            doc,
            object,
            path_object::ROTATION.index(),
            Value::Float(rotation),
        );
        set(
            doc,
            object,
            path_object::SCALE.index(),
            vector(scale.0, scale.1),
        );
    };
    place(&mut doc, (12.0, -3.0), 0.5, (2.0, 0.75));
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    let node = (doc.graph().nodes())
        .find(|node| node.kind().id() == transform_geometry::KIND.id)
        .expect("a Transform geometry")
        .id();
    let rest = Affine::IDENTITY.coefficients;
    let [translation, rotation, scale, pivot, transform] = held(&doc, node);
    assert!(holds(&translation, &[12.0, -3.0]), "{translation:?}");
    assert!(
        holds(&rotation, &[0.5]) && holds(&scale, &[2.0, 0.75]),
        "{rotation:?} {scale:?}"
    );
    assert!(holds(&pivot, &[0.0, 0.0]) && holds(&transform, &rest));
    // Moved and turned again: the same node says both, about the pivot it was given.
    set(
        &mut doc,
        node,
        transform_geometry::PIVOT.index(),
        vector(4.0, 1.0),
    );
    place(&mut doc, (5.0, 5.0), 0.25, (1.0, 1.0));
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    let [_, rotation, scale, pivot, transform] = held(&doc, node);
    assert!(
        holds(&rotation, &[0.75]) && holds(&scale, &[2.0, 0.75]),
        "{rotation:?} {scale:?}"
    );
    assert!(holds(&pivot, &[4.0, 1.0]) && holds(&transform, &rest));
    // A scale of one axis over that turn skews, which they cannot say: its transform takes it
    // after them, and they keep what they said.
    let said = held(&doc, node);
    place(&mut doc, (0.0, 0.0), 0.0, (3.0, 1.0));
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    let now = held(&doc, node);
    assert_eq!(now[..4], said[..4]);
    assert!(holds(&now[4], &Affine::scale(3.0, 1.0).coefficients));
    // A turn then goes after it, in the order they were applied.
    place(&mut doc, (0.0, 0.0), 0.6, (1.0, 1.0));
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    let now = held(&doc, node);
    assert_eq!(now[..4], said[..4]);
    let turned = Affine::rotate(0.6) * Affine::scale(3.0, 1.0);
    assert!(holds(&now[4], &turned.coefficients));
}

#[test]
fn applying_a_transform_a_link_would_replace_takes_a_transform_geometry_after_it() {
    let (mut doc, object, node) = moved_by(transform_geometry::KIND, &[]);
    let value = doc.add_node(transform::KIND).expect("a Transform");
    let from = SocketRef::new(value, transform::TRANSFORM.index());
    let into = SocketRef::new(node, transform_geometry::TRANSFORM.index());
    doc.link(from, into).expect("linked");
    let said = held(&doc, node);
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    assert_eq!(held(&doc, node), said);
    let mut chain = Vec::new();
    ops::modifiers_into(&doc, object, &mut chain);
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0], node);
}

#[test]
fn applying_a_transform_over_values_a_link_drives_goes_to_the_transform_after_them() {
    let (mut doc, object, node) = moved_by(transform_geometry::KIND, &[]);
    let turn = doc.add_node(float::KIND).expect("a number");
    set(&mut doc, turn, float::VALUE.index(), Value::Float(0.4));
    let from = SocketRef::new(turn, 0);
    let into = SocketRef::new(node, transform_geometry::ROTATION.index());
    doc.link(from, into).expect("linked");
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert!(near(&drawn(&doc), &before, 1e-9));
    assert_eq!(doc.graph().links_into(into).len(), 1);
    let [translation, .., transform] = held(&doc, node);
    assert!(holds(&translation, &[0.0, 0.0]));
    assert!(!holds(&transform, &Affine::IDENTITY.coefficients));
}
