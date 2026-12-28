//! Map Range, Clamp, Mix and Random Value nodes (#521): they decide what the page draws, and the
//! graph alone reads them the same; a Mix of colors paints in a blend mode; a Random Value gives
//! the same value for the same seed, in a document and in its file; a Mix takes another type in
//! one step, keeping what still fits; muted, they give what they pass.

mod common;

use common::{drawn, set};
use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{clamp, fill, map_range, mix, path_object, random_value};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    BlendMode, ClampMode, Document, Edit, MapRangeMode, NodeId, SocketRef, SocketType, SocketValue,
    Value, transforms,
};
use koebi_geom::Vector;

/// A document of one square `size` wide at the origin: the document and the square.
fn square(size: f64) -> (Document, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(size, size));
    let square = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
    (doc, square)
}

/// Links output `output` of `from` into input `input` of `to`.
fn link(doc: &mut Document, (from, output): (NodeId, usize), (to, input): (NodeId, usize)) {
    let (from, to) = (SocketRef::new(from, output), SocketRef::new(to, input));
    doc.link(from, to).expect("a link");
}

/// The rotation of `object`, as its fields show it.
fn turn(doc: &Document, object: NodeId) -> f64 {
    transforms::local(doc.graph(), object)
        .expect("an object")
        .rotation
}

/// What the page paints with, in order.
fn painted(doc: &Document) -> Vec<LinearRgba> {
    let program = Arc::clone(&Evaluator::new().programs(doc)[0]);
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw.color),
            _ => None,
        })
        .collect()
}

#[test]
fn map_range_and_clamp_turn_an_object_as_its_fields_show() {
    // A Value of 0.8 from 0 to 1, stepped by quarters to 0.75, onto 0 to 2 and clamped between
    // 0 and 1.
    let (mut doc, square) = square(10.0);
    let range = doc.add_node(map_range::KIND).expect("a map range");
    let bounds = doc.add_node(clamp::KIND).expect("a clamp");
    for (node, input, value) in [
        (
            range,
            map_range::MODE.index(),
            MapRangeMode::Stepped.into_value(),
        ),
        (range, map_range::VALUE.index(), Value::Float(0.8)),
        (range, map_range::TO_MAX.index(), Value::Float(2.0)),
        (bounds, clamp::MAX.index(), Value::Float(1.0)),
    ] {
        set(&mut doc, node, input, value);
    }
    link(
        &mut doc,
        (range, map_range::RESULT.index()),
        (bounds, clamp::VALUE.index()),
    );
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (range, map_range::RESULT.index()),
        (square, rotation),
    );
    assert_eq!(turn(&doc, square), 1.5);
    // Drawn as a square turned by its own 1.5.
    let (mut turned, alone) = self::square(10.0);
    set(&mut turned, alone, rotation, Value::Float(1.5));
    assert_eq!(drawn(&doc, square), drawn(&turned, alone));
    // Through the clamp: 1.
    let into = SocketRef::new(square, rotation);
    for id in doc.graph().links_into(into).to_vec() {
        doc.apply(Edit::Unlink(id)).expect("unlinked");
    }
    link(
        &mut doc,
        (bounds, clamp::RESULT.index()),
        (square, rotation),
    );
    assert_eq!(turn(&doc, square), 1.0);
    set(
        &mut doc,
        bounds,
        clamp::MODE.index(),
        ClampMode::Range.into_value(),
    );
    set(&mut doc, bounds, clamp::MIN.index(), Value::Float(3.0));
    assert_eq!(turn(&doc, square), 1.5);
    // Muted, each gives its Value: the clamp the range's 1.5, the range its own 0.8.
    ops::set_muted(&mut doc, bounds, true).expect("muted");
    assert_eq!(turn(&doc, square), 1.5);
    ops::set_muted(&mut doc, range, true).expect("muted");
    assert_eq!(turn(&doc, square), 0.8);
}

#[test]
fn a_mix_of_colors_paints_in_its_blend_mode() {
    let (mut doc, square) = square(10.0);
    let paint = (doc
        .graph()
        .links_into(SocketRef::new(square, path_object::PAINTS.index())))
    .first()
    .and_then(|&id| doc.graph().link_of(id))
    .map(|link| link.from.node)
    .expect("the square's fill");
    let node = doc.add_node(mix::color::KIND).expect("a mix");
    let (red, gray) = (
        LinearRgba::new(1.0, 0.0, 0.0, 1.0),
        LinearRgba::new(0.5, 0.5, 0.5, 1.0),
    );
    for (input, value) in [
        (
            mix::color::BLEND_MODE.index(),
            BlendMode::Multiply.into_value(),
        ),
        (mix::color::FACTOR.index(), Value::Float(1.0)),
        (mix::color::A.index(), Value::Color(red)),
        (mix::color::B.index(), Value::Color(gray)),
    ] {
        set(&mut doc, node, input, value);
    }
    link(
        &mut doc,
        (node, mix::color::RESULT.index()),
        (paint, fill::COLOR.index()),
    );
    assert_eq!(painted(&doc), [LinearRgba::new(0.5, 0.0, 0.0, 1.0)]);
    // Normal, halfway: in between.
    set(
        &mut doc,
        node,
        mix::color::BLEND_MODE.index(),
        BlendMode::Normal.into_value(),
    );
    set(
        &mut doc,
        node,
        mix::color::FACTOR.index(),
        Value::Float(0.5),
    );
    assert_eq!(painted(&doc), [LinearRgba::new(0.75, 0.25, 0.25, 1.0)]);
    // Muted, A.
    ops::set_muted(&mut doc, node, true).expect("muted");
    assert_eq!(painted(&doc), [red]);
}

#[test]
fn a_random_value_gives_the_same_value_for_the_same_seed_and_keeps_it_in_a_file() {
    let (mut doc, square) = square(10.0);
    let node = doc
        .add_node(random_value::float::KIND)
        .expect("a random value");
    set(
        &mut doc,
        node,
        random_value::float::SEED.index(),
        Value::Int(42),
    );
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, random_value::float::VALUE.index()),
        (square, rotation),
    );
    let drawn_turn = turn(&doc, square);
    assert_eq!(drawn_turn, random_value::numbers(42, 0.0, 1.0));
    assert!((0.0..1.0).contains(&drawn_turn));
    // Another seed, another turn; the same seed again, the same one.
    set(
        &mut doc,
        node,
        random_value::float::SEED.index(),
        Value::Int(43),
    );
    assert_ne!(turn(&doc, square), drawn_turn);
    set(
        &mut doc,
        node,
        random_value::float::SEED.index(),
        Value::Int(42),
    );
    assert_eq!(turn(&doc, square), drawn_turn);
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
    assert_eq!(turn(&opened.document, square), drawn_turn);
    assert_eq!(file::write(&opened), bytes);
}

#[test]
fn a_mix_taking_another_type_keeps_its_factor_in_one_step() {
    let (mut doc, square) = square(10.0);
    let node = doc.add_node(mix::float::KIND).expect("a mix");
    set(
        &mut doc,
        node,
        mix::float::FACTOR.index(),
        Value::Float(0.25),
    );
    set(&mut doc, node, mix::float::B.index(), Value::Float(4.0));
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, mix::float::RESULT.index()),
        (square, rotation),
    );
    assert_eq!(turn(&doc, square), 1.0);
    // Vectors: its Factor kept, its numbers A and B the vectors' own, its link kept invalid.
    let steps = doc.undo_labels().count();
    assert!(ops::set_data_type(&mut doc, &[], node, SocketType::Vector).expect("retyped"));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let retyped = doc.graph().node(node).expect("the same node");
    assert_eq!(
        retyped.input(mix::vector::FACTOR.index()),
        Some(&Value::Float(0.25))
    );
    assert_eq!(
        retyped.input(mix::vector::B.index()),
        Some(&Value::Vector(Vector::new(1.0, 1.0)))
    );
    assert_eq!(doc.graph().links_of(node).count(), 1);
    // Colors: a blend mode of its own, the Factor still.
    assert!(ops::set_data_type(&mut doc, &[], node, SocketType::Color).expect("retyped"));
    let retyped = doc.graph().node(node).expect("the same node");
    assert_eq!(
        retyped.input(mix::color::FACTOR.index()),
        Some(&Value::Float(0.25))
    );
    assert_eq!(
        retyped.input(mix::color::BLEND_MODE.index()),
        Some(&BlendMode::Normal.into_value())
    );
    // Undone twice, the numbers again.
    assert!(doc.undo() && doc.undo());
    assert_eq!(turn(&doc, square), 1.0);
}
