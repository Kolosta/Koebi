//! Marks count on the width their stroke draws with (#348): converting a mark's distance and its
//! objects' sizes between shares of that width and lengths, and sizing an object added, read the
//! width as evaluation does, through the link a node gives it, so that the drawing stays.

mod common;

use std::sync::Arc;

use common::outlines;
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{float, stroke};
use koebi_doc::marks::edit::ObjectList;
use koebi_doc::marks::{MarkObject, MarkShape, MarkSide, StrokeMark};
use koebi_doc::ops::{self, Shape};
use koebi_doc::session::{DefaultStroke, MarkRef, NewMark};
use koebi_doc::{Document, NodeId, SocketRef, Value};
use koebi_geom::{Contours, Vector};

/// A square stroked 2 wide as set, its width driven by a Float node holding 6, a mark half the
/// width away holding an object as wide as the stroke: the document, the stroke and its mark.
fn driven_width() -> (Document, NodeId, MarkRef) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = Shape::Rectangle(Vector::new(40.0, 40.0));
    let square = ops::add_shape(&mut doc, page.stack, square).expect("a square");
    let set = DefaultStroke {
        color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
        width: 2.0,
    };
    ops::set_stroke(&mut doc, square, Some(set)).expect("a stroke");
    let paint = ops::mark_strokes(&doc, square).last().expect("its stroke");
    let width = doc.add_node(float::KIND).expect("a float");
    ops::set_property(&mut doc, width, float::VALUE.index(), Value::Float(6.0)).expect("set");
    let out = float::KIND
        .pass_through_of(float::VALUE.index())
        .expect("passed");
    let to = SocketRef::new(paint, stroke::WIDTH.index());
    doc.link(SocketRef::new(width, out), to).expect("a link");
    let mark = StrokeMark {
        side: MarkSide::Left,
        offset: 50.0,
        objects: vec![MarkObject::default()],
        ..NewMark::tick(0, 0.5)
    };
    let mark = ops::add_mark(&mut doc, paint, mark).expect("a mark");
    (doc, paint, mark)
}

/// What the page draws, bottom first.
fn drawn(doc: &Document) -> Vec<Arc<Contours>> {
    outlines(&mut Evaluator::new(), doc)
}

/// The mark's distance, its first object's size, and whether they count in shares.
fn held(doc: &Document, paint: NodeId) -> (f64, f64, bool) {
    let mark = &ops::stroke_settings(doc, paint).expect("a stroke").marks[0];
    let size = mark.objects.first().map_or(0.0, |object| object.size);
    (mark.offset, size, mark.in_percent())
}

#[test]
fn the_width_marks_count_on_is_the_one_a_link_gives() {
    let (doc, paint, _) = driven_width();
    assert_eq!(ops::stroke_width(&doc, paint), Some(6.0));
}

#[test]
fn converting_the_marks_of_a_stroke_whose_width_is_linked_keeps_the_drawing() {
    let (mut doc, paint, mark) = driven_width();
    let before = drawn(&doc);
    // In lengths: half of the 6 the stroke draws with, not of the 2 set on it.
    assert_eq!(ops::count_marks_in(&mut doc, &[mark], false), Ok(1));
    assert_eq!(held(&doc, paint), (3.0, 6.0, false));
    assert_eq!(drawn(&doc), before);
    // Back in shares, the same.
    assert_eq!(ops::count_marks_in(&mut doc, &[mark], true), Ok(1));
    assert_eq!(held(&doc, paint), (50.0, 100.0, true));
    assert_eq!(drawn(&doc), before);
}

#[test]
fn an_object_added_to_a_mark_in_lengths_is_as_wide_as_the_stroke_draws() {
    let (mut doc, paint, mark) = driven_width();
    assert_eq!(ops::count_marks_in(&mut doc, &[mark], false), Ok(1));
    let added = ops::add_mark_objects(&mut doc, &[mark], ObjectList::Mark, MarkShape::Circle);
    assert_eq!(added, Ok(1));
    let object = &ops::stroke_settings(&doc, paint).expect("a stroke").marks[0].objects[1];
    assert_eq!(
        (object.shape, object.size, object.percent),
        (MarkShape::Circle, 6.0, false)
    );
}
