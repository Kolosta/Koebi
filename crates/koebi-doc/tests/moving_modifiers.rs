//! What moves geometry as modifiers of path objects: Transform, Translate, Rotate and Scale
//! geometry in an object's chain, beside a Boolean reading the object's space. Applying the
//! object's transform moves that space, and each of them moves on in it what it moved, about the
//! same point of the drawing, or the object is left as it was.

mod common;

use common::{modifiers, outlines, set};
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    boolean, float, path_object, rectangle, rotate_geometry, scale_geometry, transform_geometry,
    translate_geometry, vector,
};
use koebi_doc::ops::{self, Apply, OpError, Shape};
use koebi_doc::{Document, NodeId, NodeKind, SocketRef, Value};
use koebi_geom::{Affine, Contour, Point, Segment, Vector};

/// The three that move geometry one way each.
const ONE_WAY: [&NodeKind; 3] = [
    translate_geometry::KIND,
    rotate_geometry::KIND,
    scale_geometry::KIND,
];

fn xy(x: f64, y: f64) -> Value {
    Value::Vector(Vector::new(x, y))
}

/// Values that move something, for a modifier of `kind`.
fn values(kind: &NodeKind) -> Vec<(usize, Value)> {
    if kind.id == translate_geometry::KIND.id {
        vec![(translate_geometry::TRANSLATION.index(), xy(12.0, -4.0))]
    } else if kind.id == rotate_geometry::KIND.id {
        vec![
            (rotate_geometry::ANGLE.index(), Value::Float(0.3)),
            (rotate_geometry::PIVOT.index(), xy(20.0, 10.0)),
        ]
    } else {
        vec![
            (scale_geometry::SCALE.index(), xy(1.5, 0.75)),
            (scale_geometry::PIVOT.index(), xy(20.0, 10.0)),
        ]
    }
}

/// How the host of [`cut_with`] is placed: its rotation and its scale, at (10, 5).
type Placed = (f64, (f64, f64));

/// A 100 × 60 rectangle a square cuts, with a modifier of `kind` set by `values` before its
/// Boolean or after it, then placed: the document, the rectangle and the modifier.
fn cut_with(
    kind: &'static NodeKind,
    values: &[(usize, Value)],
    is_before: bool,
    (rotation, scale): Placed,
) -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let mut shape = |size: Vector| {
        ops::add_shape(&mut doc, page.stack, Shape::Rectangle(size)).expect("a shape")
    };
    let host = shape(Vector::new(100.0, 60.0));
    let cutter = shape(Vector::new(40.0, 40.0));
    ops::set_location(&mut doc, cutter, Vector::new(55.0, 20.0)).expect("placed");
    let cut = ops::add_modifier(&mut doc, host, boolean::KIND).expect("a Boolean");
    ops::set_operand(&mut doc, cut, Some(cutter)).expect("an operand");
    let moved = ops::add_modifier(&mut doc, host, kind).expect("a modifier");
    if is_before {
        ops::move_modifier(&mut doc, host, moved, 0).expect("first");
    }
    for (input, value) in values {
        set(&mut doc, moved, *input, value.clone());
    }
    ops::set_location(&mut doc, host, Vector::new(10.0, 5.0)).expect("placed");
    set(
        &mut doc,
        host,
        path_object::ROTATION.index(),
        Value::Float(rotation),
    );
    set(
        &mut doc,
        host,
        path_object::SCALE.index(),
        xy(scale.0, scale.1),
    );
    (doc, host, moved)
}

/// The points `doc` draws its outlines through, in the world.
fn drawn(doc: &Document) -> Vec<Point> {
    (outlines(&mut Evaluator::new(), doc).iter())
        .flat_map(|contours| contours.contours())
        .flat_map(Contour::segments)
        .map(Segment::start)
        .collect()
}

/// Whether the points of `a` are those of `b`, whatever they start from: a mirror turns
/// contours the other way.
fn same(a: &[Point], b: &[Point]) -> bool {
    let near = |p: &Point, q: &Point| (p.x - q.x).abs().max((p.y - q.y).abs()) <= 1e-6;
    a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| near(p, q)))
}

/// The numbers input `input` of `node` holds; none for a value of another type.
fn numbers(doc: &Document, node: NodeId, input: usize) -> Vec<f64> {
    match doc.graph().node(node).and_then(|node| node.input(input)) {
        Some(Value::Float(number)) => vec![*number],
        Some(Value::Vector(vector)) => vec![vector.x, vector.y],
        Some(Value::Transform(affine)) => affine.coefficients.to_vec(),
        _ => Vec::new(),
    }
}

/// Whether input `input` of `node` holds `expected`, within a hair.
fn holds(doc: &Document, node: NodeId, input: usize, expected: &[f64]) -> bool {
    let found = numbers(doc, node, input);
    found.len() == expected.len() && (found.iter().zip(expected)).all(|(a, b)| (a - b).abs() < 1e-9)
}

/// Where (20, 10), the pivot of [`values`], lies in the space of the host once its placement by
/// `placed` is applied: all of it but a mirror along x, which its transform keeps.
fn placed_pivot((rotation, scale): Placed) -> [f64; 2] {
    let kept = if scale.0 < 0.0 { -1.0 } else { 1.0 };
    let baked = Affine::scale(kept, 1.0)
        * Affine::translate(Vector::new(10.0, 5.0))
        * Affine::rotate(rotation)
        * Affine::scale(scale.0, scale.1);
    let pivot = baked * Point::new(20.0, 10.0);
    [pivot.x, pivot.y]
}

#[test]
fn what_moves_geometry_one_way_is_a_modifier_its_object_is_read_through() {
    for kind in ONE_WAY {
        let (mut doc, page) = ops::new_document().expect("a document");
        let shape = Shape::Rectangle(Vector::new(40.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
        let below = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
        let moved = ops::add_modifier(&mut doc, object, kind).expect("added");
        for (input, value) in values(kind) {
            set(&mut doc, moved, input, value);
        }
        // The chain goes on through it, up to the shape.
        assert_eq!(modifiers(&doc, object), [below, moved], "{}", kind.id);
        assert_eq!(ops::type_of(&doc, object), Some(rectangle::KIND.id));
        assert_eq!(ops::customization(&doc, object), []);
        // Back to its automatic form, it keeps its shape and what moves it.
        let before = drawn(&doc);
        assert_ne!(before, []);
        ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
        assert!(same(&drawn(&doc), &before), "{}", kind.id);
        assert_eq!(modifiers(&doc, object), [below, moved]);
    }
}

#[test]
fn applying_a_transform_keeps_what_a_boolean_cuts_with_what_moves_beside_it() {
    // A turn and a scale of both axes alike: every one of them can follow, its lengths grown,
    // its pivot at the same point of the drawing. A Scale of two factors follows no turn.
    let turned = (0.4, (2.0, 2.0));
    let straight = (0.0, (2.0, 0.5));
    let quarter = (core::f64::consts::FRAC_PI_2, (2.0, 0.5));
    let mirrored = (0.4, (-2.0, 2.0));
    for (kind, placed) in [
        (translate_geometry::KIND, turned),
        (translate_geometry::KIND, straight),
        (translate_geometry::KIND, (0.7, (3.0, -0.5))),
        (rotate_geometry::KIND, turned),
        (rotate_geometry::KIND, mirrored),
        (scale_geometry::KIND, straight),
        (scale_geometry::KIND, quarter),
    ] {
        for is_before in [true, false] {
            let (mut doc, host, moved) = cut_with(kind, &values(kind), is_before, placed);
            let before = drawn(&doc);
            ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
            let case = format!("{} under {placed:?}, before: {is_before}", kind.id);
            assert!(same(&drawn(&doc), &before), "{case}");
            assert_eq!(ops::customization(&doc, host), [], "{case}");
            if kind.id == rotate_geometry::KIND.id {
                assert!(holds(&doc, moved, rotate_geometry::ANGLE.index(), &[0.3]));
                let pivot = rotate_geometry::PIVOT.index();
                assert!(holds(&doc, moved, pivot, &placed_pivot(placed)), "{case}");
            } else if kind.id == scale_geometry::KIND.id {
                // A quarter turn exchanges the axes.
                let scale = if placed == quarter {
                    [0.75, 1.5]
                } else {
                    [1.5, 0.75]
                };
                assert!(holds(&doc, moved, scale_geometry::SCALE.index(), &scale));
                let pivot = scale_geometry::PIVOT.index();
                assert!(holds(&doc, moved, pivot, &placed_pivot(placed)), "{case}");
            }
        }
    }
}

#[test]
fn an_object_whose_turns_or_scales_cannot_follow_its_transform_is_left_as_it_was() {
    // A turn of what a stretch made is no turn; a scale along the axes, turned, no scale along
    // them.
    for (kind, placed) in [
        (rotate_geometry::KIND, (0.0, (2.0, 1.0))),
        (scale_geometry::KIND, (0.4, (1.0, 1.0))),
    ] {
        let (mut doc, host, _) = cut_with(kind, &values(kind), true, placed);
        let before = doc.graph().clone();
        assert_eq!(
            ops::apply_transform(&mut doc, host, Apply::All),
            Err(OpError::Inexact),
            "{}",
            kind.id
        );
        assert_eq!(doc.graph(), &before);
    }
    // A half turn follows any transform, and so does a scale of both axes alike any turn.
    let half = [(
        rotate_geometry::ANGLE.index(),
        Value::Float(core::f64::consts::PI),
    )];
    let alike = [(scale_geometry::SCALE.index(), xy(1.5, 1.5))];
    for (kind, values, placed) in [
        (rotate_geometry::KIND, half, (0.4, (2.0, 1.0))),
        (scale_geometry::KIND, alike, (0.4, (2.0, 1.0))),
    ] {
        let (mut doc, host, _) = cut_with(kind, &values, true, placed);
        let before = drawn(&doc);
        ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
        assert!(same(&drawn(&doc), &before), "{}", kind.id);
    }
}

#[test]
fn an_object_whose_moves_a_link_drives_is_left_as_it_was() {
    for (kind, input) in [
        (
            transform_geometry::KIND,
            transform_geometry::TRANSLATION.index(),
        ),
        (transform_geometry::KIND, transform_geometry::PIVOT.index()),
        (
            translate_geometry::KIND,
            translate_geometry::TRANSLATION.index(),
        ),
        (rotate_geometry::KIND, rotate_geometry::ANGLE.index()),
        (rotate_geometry::KIND, rotate_geometry::PIVOT.index()),
        (scale_geometry::KIND, scale_geometry::SCALE.index()),
        (scale_geometry::KIND, scale_geometry::PIVOT.index()),
    ] {
        let (mut doc, host, moved) = cut_with(kind, &[], true, (0.0, (2.0, 2.0)));
        let is_number =
            input == rotate_geometry::ANGLE.index() && kind.id == rotate_geometry::KIND.id;
        let value = if is_number { float::KIND } else { vector::KIND };
        let value = doc.add_node(value).expect("a value");
        doc.link(SocketRef::new(value, 0), SocketRef::new(moved, input))
            .expect("linked");
        let before = doc.graph().clone();
        assert_eq!(
            ops::apply_transform(&mut doc, host, Apply::All),
            Err(OpError::Driven),
            "{} {input}",
            kind.id
        );
        assert_eq!(doc.graph(), &before);
    }
}

/// A Transform geometry's own values: a move, a turn and a scale about (20, 10).
fn own_values(scale: (f64, f64)) -> Vec<(usize, Value)> {
    vec![
        (transform_geometry::TRANSLATION.index(), xy(12.0, -4.0)),
        (transform_geometry::ROTATION.index(), Value::Float(0.3)),
        (transform_geometry::SCALE.index(), xy(scale.0, scale.1)),
        (transform_geometry::PIVOT.index(), xy(20.0, 10.0)),
    ]
}

#[test]
fn a_transform_beside_a_boolean_follows_in_its_own_values_about_the_same_point() {
    let rest = Affine::IDENTITY.coefficients;
    let transform = transform_geometry::TRANSFORM.index();
    // Under a turn and a scale of both axes alike, its own values hold what it does: the same
    // turn and scale, its move grown and turned.
    let placed = (0.4, (2.0, 2.0));
    let (mut doc, host, moved) = cut_with(
        transform_geometry::KIND,
        &own_values((1.5, 1.5)),
        true,
        placed,
    );
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    assert!(same(&drawn(&doc), &before));
    let translation =
        (Affine::rotate(0.4) * Affine::scale(2.0, 2.0)).apply_vector(Vector::new(12.0, -4.0));
    for (input, expected) in [
        (
            transform_geometry::TRANSLATION,
            [translation.x, translation.y],
        ),
        (transform_geometry::SCALE, [1.5, 1.5]),
        (transform_geometry::PIVOT, placed_pivot(placed)),
    ] {
        assert!(holds(&doc, moved, input.index(), &expected), "{input:?}");
    }
    assert!(holds(
        &doc,
        moved,
        transform_geometry::ROTATION.index(),
        &[0.3]
    ));
    // At rest it stays, exactly: its field stays hidden.
    assert_eq!(numbers(&doc, moved, transform), rest);
    // Under a stretch, its turn would be a skew: its transform holds it all, about nothing.
    let placed = (0.4, (2.0, 0.5));
    let (mut doc, host, moved) = cut_with(
        transform_geometry::KIND,
        &own_values((1.5, 0.75)),
        true,
        placed,
    );
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    assert!(same(&drawn(&doc), &before));
    assert!(holds(
        &doc,
        moved,
        transform_geometry::ROTATION.index(),
        &[0.0]
    ));
    assert!(holds(
        &doc,
        moved,
        transform_geometry::SCALE.index(),
        &[1.0, 1.0]
    ));
    assert!(!holds(&doc, moved, transform, &rest));
}

#[test]
fn a_transform_set_in_both_ways_keeps_both_beside_a_boolean() {
    // Its own values say what they said, the transform after them what it did.
    let mut values = own_values((1.5, 1.5));
    let skew = Affine::new([1.0, 0.0, 0.5, 1.0, 3.0, 0.0]);
    let transform = transform_geometry::TRANSFORM.index();
    values.push((transform, Value::Transform(skew)));
    let placed = (0.4, (2.0, 2.0));
    let (mut doc, host, moved) = cut_with(transform_geometry::KIND, &values, false, placed);
    let before = drawn(&doc);
    ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    assert!(same(&drawn(&doc), &before));
    assert!(holds(
        &doc,
        moved,
        transform_geometry::ROTATION.index(),
        &[0.3]
    ));
    assert!(holds(
        &doc,
        moved,
        transform_geometry::SCALE.index(),
        &[1.5, 1.5]
    ));
    let baked =
        Affine::translate(Vector::new(10.0, 5.0)) * Affine::rotate(0.4) * Affine::scale(2.0, 2.0);
    let followed = baked * skew * baked.inverse().expect("a placement that undoes");
    assert!(holds(&doc, moved, transform, &followed.coefficients));
}
