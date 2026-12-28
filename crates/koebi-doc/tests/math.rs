//! Math and Vector Math nodes (#521): what they compute drives what the page draws, and the
//! graph alone reads it the same, for the editors' fields and the marks' widths; they chain,
//! mute, and survive a file.

mod common;

use common::{drawn, near, rect, set};
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{math, path_object, stroke, vector_math};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::DefaultStroke;
use koebi_doc::transforms;
use koebi_doc::{Document, MathOp, NodeId, SocketRef, SocketValue, Value, VectorMathOp};
use koebi_geom::Vector;

/// A document of one square 10 wide at the origin: the document and the square.
fn square() -> (Document, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let square = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
    (doc, square)
}

/// A Math node doing `op` on `a` and `b`.
fn math_node(doc: &mut Document, op: MathOp, a: f64, b: f64) -> NodeId {
    let node = doc.add_node(math::KIND).expect("a math node");
    set(doc, node, math::OPERATION.index(), op.into_value());
    set(doc, node, math::A.index(), Value::Float(a));
    set(doc, node, math::B.index(), Value::Float(b));
    node
}

/// Links output `output` of `from` into input `input` of `to`.
fn link(doc: &mut Document, (from, output): (NodeId, usize), (to, input): (NodeId, usize)) {
    let (from, to) = (SocketRef::new(from, output), SocketRef::new(to, input));
    doc.link(from, to).expect("a link");
}

#[test]
fn a_vector_math_node_places_an_object_where_its_fields_say() {
    let (mut doc, square) = square();
    let node = doc.add_node(vector_math::KIND).expect("a vector math node");
    set(
        &mut doc,
        node,
        vector_math::A.index(),
        Value::Vector(Vector::new(10.0, 20.0)),
    );
    set(
        &mut doc,
        node,
        vector_math::B.index(),
        Value::Vector(Vector::new(5.0, 5.0)),
    );
    let location = path_object::LOCATION.index();
    link(
        &mut doc,
        (node, vector_math::VECTOR.index()),
        (square, location),
    );
    // Drawn there, and its fields show it there.
    assert!(near(
        drawn(&doc, square),
        rect(10.0, 20.0, 20.0, 30.0),
        1e-9
    ));
    let input = SocketRef::new(square, location);
    let shown = transforms::input_value(doc.graph(), input);
    assert_eq!(shown, Some(Value::Vector(Vector::new(15.0, 25.0))));
    assert_eq!(
        transforms::local(doc.graph(), square).unwrap().location,
        Vector::new(15.0, 25.0)
    );
    // Another operation, another place.
    let op = VectorMathOp::Scale.into_value();
    set(&mut doc, node, vector_math::OPERATION.index(), op);
    set(
        &mut doc,
        node,
        vector_math::SCALE.index(),
        Value::Float(3.0),
    );
    assert!(near(
        drawn(&doc, square),
        rect(25.0, 55.0, 35.0, 65.0),
        1e-9
    ));
}

#[test]
fn math_nodes_chain_into_an_object_s_rotation() {
    let (mut doc, square) = square();
    // (2 + 4) × 5 turned into degrees by a node of its own: a turn of 30 × π / 180 radians.
    let sum = math_node(&mut doc, MathOp::Add, 2.0, 4.0);
    let product = math_node(&mut doc, MathOp::Multiply, 0.0, 5.0);
    link(
        &mut doc,
        (sum, math::VALUE.index()),
        (product, math::A.index()),
    );
    let radians = math_node(&mut doc, MathOp::ToRadians, 0.0, 0.0);
    link(
        &mut doc,
        (product, math::VALUE.index()),
        (radians, math::A.index()),
    );
    let rotation = path_object::ROTATION.index();
    link(&mut doc, (radians, math::VALUE.index()), (square, rotation));
    let turned = transforms::local(doc.graph(), square).unwrap().rotation;
    assert!((turned - 30_f64.to_radians()).abs() < 1e-12, "{turned}");
    // Its bounds turn with it: wider than the square.
    let bounds = drawn(&doc, square).expect("drawn");
    assert!(bounds.width() > 10.0 + 1e-6);
}

#[test]
fn an_output_read_by_several_inputs_is_worked_out_once() {
    // 64 nodes, each adding the one before to itself: read twice at each node, the first would
    // be worked out 2^63 times. 2^-64 doubled 64 times is 1.
    let (mut doc, square) = square();
    let mut last = math_node(&mut doc, MathOp::Add, 2_f64.powi(-64), 2_f64.powi(-64));
    for _ in 1..64 {
        let next = math_node(&mut doc, MathOp::Add, 0.0, 0.0);
        link(
            &mut doc,
            (last, math::VALUE.index()),
            (next, math::A.index()),
        );
        link(
            &mut doc,
            (last, math::VALUE.index()),
            (next, math::B.index()),
        );
        last = next;
    }
    let rotation = path_object::ROTATION.index();
    link(&mut doc, (last, math::VALUE.index()), (square, rotation));
    assert_eq!(
        transforms::local(doc.graph(), square).unwrap().rotation,
        1.0
    );
    // Drawn as a square turned by its own rotation of 1.
    let chained = drawn(&doc, square);
    let (mut turned, square) = self::square();
    set(&mut turned, square, rotation, Value::Float(1.0));
    assert_eq!(chained, drawn(&turned, square));
}

#[test]
fn a_muted_math_node_passes_its_first_number_on() {
    let (mut doc, square) = square();
    let node = math_node(&mut doc, MathOp::Multiply, 0.25, 2.0);
    let rotation = path_object::ROTATION.index();
    link(&mut doc, (node, math::VALUE.index()), (square, rotation));
    let turn = |doc: &Document| transforms::local(doc.graph(), square).unwrap().rotation;
    assert_eq!(turn(&doc), 0.5);
    ops::set_muted(&mut doc, node, true).expect("muted");
    assert_eq!(turn(&doc), 0.25);
    // Drawn as the square turned by A alone.
    let (mut turned, alone) = self::square();
    set(&mut turned, alone, rotation, Value::Float(0.25));
    assert_eq!(drawn(&doc, square), drawn(&turned, alone));
}

#[test]
fn a_muted_vector_math_node_gives_a_and_its_scale() {
    // Its Vector gives A, and its Value its first number, the Scale: a muted Length turns what
    // it drives by the Scale.
    let (mut doc, square) = square();
    let node = doc.add_node(vector_math::KIND).expect("a vector math node");
    let op = VectorMathOp::Length.into_value();
    set(&mut doc, node, vector_math::OPERATION.index(), op);
    let a = Value::Vector(Vector::new(3.0, 4.0));
    set(&mut doc, node, vector_math::A.index(), a.clone());
    set(
        &mut doc,
        node,
        vector_math::SCALE.index(),
        Value::Float(0.5),
    );
    let (location, rotation) = (path_object::LOCATION.index(), path_object::ROTATION.index());
    link(
        &mut doc,
        (node, vector_math::VECTOR.index()),
        (square, location),
    );
    link(
        &mut doc,
        (node, vector_math::VALUE.index()),
        (square, rotation),
    );
    let local = |doc: &Document| transforms::local(doc.graph(), square).unwrap();
    assert_eq!(local(&doc).location, Vector::ZERO);
    assert_eq!(local(&doc).rotation, 5.0);
    ops::set_muted(&mut doc, node, true).expect("muted");
    assert_eq!(local(&doc).location, Vector::new(3.0, 4.0));
    assert_eq!(local(&doc).rotation, 0.5);
    let (mut placed, alone) = self::square();
    set(&mut placed, alone, location, a);
    set(&mut placed, alone, rotation, Value::Float(0.5));
    assert_eq!(drawn(&doc, square), drawn(&placed, alone));
}

#[test]
fn clamped_results_stay_between_zero_and_one() {
    let (mut doc, square) = square();
    let node = math_node(&mut doc, MathOp::Add, 0.75, 0.5);
    let opacity = path_object::OPACITY.index();
    link(&mut doc, (node, math::VALUE.index()), (square, opacity));
    let shown = |doc: &Document| ops::opacity(doc, square).unwrap().value;
    assert_eq!(shown(&doc), 1.25);
    set(&mut doc, node, math::CLAMP.index(), Value::Bool(true));
    assert_eq!(shown(&doc), 1.0);
}

#[test]
fn marks_count_on_the_width_a_math_node_gives() {
    let (mut doc, square) = square();
    let set_stroke = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 1.0,
    };
    ops::set_stroke(&mut doc, square, Some(set_stroke)).expect("a stroke");
    let paint = ops::mark_strokes(&doc, square).last().expect("its stroke");
    let node = math_node(&mut doc, MathOp::Power, 2.0, 3.0);
    link(
        &mut doc,
        (node, math::VALUE.index()),
        (paint, stroke::WIDTH.index()),
    );
    assert_eq!(ops::stroke_width(&doc, paint), Some(8.0));
}

#[test]
fn math_nodes_survive_a_file() {
    let (mut doc, square) = square();
    let node = math_node(&mut doc, MathOp::PingPong, 3.0, 2.0);
    set(&mut doc, node, math::CLAMP.index(), Value::Bool(true));
    let vectors = doc.add_node(vector_math::KIND).expect("a vector math node");
    let op = VectorMathOp::Reflect.into_value();
    set(&mut doc, vectors, vector_math::OPERATION.index(), op);
    let location = path_object::LOCATION.index();
    link(
        &mut doc,
        (vectors, vector_math::VECTOR.index()),
        (square, location),
    );
    link(
        &mut doc,
        (node, math::VALUE.index()),
        (vectors, vector_math::ANGLE.index()),
    );
    let saved = DocumentFile {
        document: doc,
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    };
    let bytes = file::write(&saved);
    let (opened, issues) = file::read(&bytes).expect("it opens");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(file::write(&opened), bytes);
}
