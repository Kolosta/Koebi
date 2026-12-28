//! Equal shapes draw equal pixels (#515): two objects of one shape, each in the space of its
//! own Transform node, the two equal, at equal locations, cover the same pixels exactly,
//! whichever of them draws.

mod common;

use std::sync::Arc;

use koebi_canvas::View;
use koebi_core::Extent;
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{path_object, transform};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, NodeId, SocketRef, Value};
use koebi_geom::{Point, Vector};
use koebi_testkit::gpu_or_skip;

/// Two equal rectangles at one location, each in the space of a Transform node moving by
/// (40, 30) and turning by 0.3 rad: the document and both.
fn equal_pair() -> (Document, [NodeId; 2]) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = [0, 1].map(|_| {
        let shape = Shape::Rectangle(Vector::new(30.0, 18.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a rectangle");
        ops::set_location(&mut doc, object, Vector::new(4.5, -3.25)).expect("placed");
        let space = doc.add_node(transform::KIND).expect("a transform");
        for (input, value) in [
            (
                transform::LOCATION.index(),
                Value::Vector(Vector::new(40.0, 30.0)),
            ),
            (transform::ROTATION.index(), Value::Float(0.3)),
        ] {
            ops::set_property(&mut doc, space, input, value).expect("set");
        }
        let from = SocketRef::new(space, transform::TRANSFORM.index());
        let to = SocketRef::new(object, path_object::PARENT.index());
        doc.link(from, to).expect("a link");
        object
    });
    (doc, objects)
}

#[test]
fn equal_objects_in_equal_spaces_cover_the_same_pixels() {
    let Some(gpu) = gpu_or_skip("equal_objects_in_equal_spaces_cover_the_same_pixels") else {
        return;
    };
    let (mut doc, [first, second]) = equal_pair();
    let view = View {
        center: Point::new(44.0, 27.0),
        zoom: 3.0,
        extent: Extent::new(160, 120),
    };
    // Each drawn alone, by a canvas of its own.
    let mut alone = |shown: NodeId, hidden: NodeId| {
        ops::set_visible(&mut doc, shown, true).expect("shown");
        ops::set_visible(&mut doc, hidden, false).expect("hidden");
        let program = Arc::clone(&Evaluator::new().programs(&doc)[0]);
        common::render(&gpu, &program, &view)
    };
    // Bit for bit.
    let bits = |pixels: Vec<[f32; 4]>| -> Vec<[u32; 4]> {
        pixels.iter().map(|pixel| pixel.map(f32::to_bits)).collect()
    };
    let drawn = bits(alone(first, second));
    let other = bits(alone(second, first));
    // Turned, its edges cover pixels in part, mixing its fill with the page: those must match
    // too.
    let width = view.extent.width as usize;
    let center = view.extent.height as usize / 2 * width + width / 2;
    let (page, fill) = (drawn[0], drawn[center]);
    assert_ne!(page, fill);
    assert!(drawn.iter().any(|&pixel| pixel != page && pixel != fill));
    let differing = drawn.iter().zip(&other).filter(|(a, b)| a != b).count();
    assert_eq!(differing, 0, "pixels that differ between equal objects");
    gpu.assert_no_validation_errors();
}
