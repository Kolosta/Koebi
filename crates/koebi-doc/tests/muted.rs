//! Muted nodes: a muted paint paints nothing, a muted modifier passes its geometry through, a
//! muted value gives its input of the same type or nothing, as evaluation and the static
//! reader alike see it. One step each, kept by copies and files; the nodes that hold the rest
//! (the document, pages, objects) cannot be muted.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, Program, Step};
use koebi_doc::kinds::{
    blend, color, document, fill, float, instanced_fill, mask, merge, path_object, pattern_fill,
    preview, rectangle, stroke, transform, transform_geometry, vector,
};
use koebi_doc::ops::{self, Apply, OpError, Shape};
use koebi_doc::{Document, Edit, EditError, NodeId, SocketRef, Value, file, transforms};
use koebi_geom::{Affine, Vector};

/// A page with a 10 by 10 square, filled and stroked, and its fill and stroke.
fn square() -> (Document, NodeId, NodeId, NodeId) {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 10.0)))
        .expect("a square");
    let fill = ops::add_fill(&mut doc, square).expect("a fill");
    let stroke = ops::add_stroke(&mut doc, square).expect("a stroke");
    doc.reset_history();
    (doc, square, fill, stroke)
}

fn program(evaluator: &mut Evaluator, doc: &Document) -> Arc<Program> {
    Arc::clone(&evaluator.programs(doc)[0])
}

/// What `program` draws: each draw's color, and whether it is a stroke's.
fn drawn(program: &Program) -> Vec<(LinearRgba, bool)> {
    program
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::Draw(Draw { color, line, .. }) => Some((*color, line.is_some())),
            _ => None,
        })
        .collect()
}

/// What the first page's program draws, from `evaluator` kept across edits: the same as a
/// fresh evaluator draws.
fn painted(evaluator: &mut Evaluator, doc: &Document) -> Vec<(LinearRgba, bool)> {
    let kept = drawn(&program(evaluator, doc));
    assert_eq!(kept, drawn(&program(&mut Evaluator::new(), doc)));
    kept
}

#[test]
fn a_muted_paint_paints_nothing_until_unmuted_in_one_step_each() {
    let (mut doc, _, fill, stroke) = square();
    let mut evaluator = Evaluator::new();
    let all = painted(&mut evaluator, &doc);
    let strokes =
        |paints: &[(LinearRgba, bool)]| paints.iter().filter(|(_, stroke)| *stroke).count();
    ops::set_muted(&mut doc, fill, true).expect("muted");
    assert!(doc.graph().node(fill).expect("the fill").is_muted());
    let unfilled = painted(&mut evaluator, &doc);
    assert_eq!(unfilled.len(), all.len() - 1);
    assert_eq!(strokes(&unfilled), strokes(&all));
    ops::set_muted(&mut doc, stroke, true).expect("muted");
    assert_eq!(strokes(&painted(&mut evaluator, &doc)), strokes(&all) - 1);
    assert_eq!(
        doc.undo_labels().take(2).collect::<Vec<_>>(),
        ["Mute", "Mute"]
    );
    assert!(doc.undo());
    assert_eq!(painted(&mut evaluator, &doc), unfilled);
    assert!(doc.undo());
    assert_eq!(painted(&mut evaluator, &doc), all);
    // Muted again then unmuted: back as it was.
    ops::set_muted(&mut doc, fill, true).expect("muted");
    ops::set_muted(&mut doc, fill, false).expect("unmuted");
    assert_eq!(painted(&mut evaluator, &doc), all);
    assert_eq!(doc.undo_labels().last(), Some("Unmute"));
}

#[test]
fn muting_what_is_muted_already_makes_no_step() {
    let (mut doc, _, fill, _) = square();
    ops::set_muted(&mut doc, fill, false).expect("nothing to change");
    assert_eq!(doc.undo_labels().count(), 0);
    ops::set_muted(&mut doc, fill, true).expect("muted");
    ops::set_muted(&mut doc, fill, true).expect("nothing to change");
    assert_eq!(doc.undo_labels().count(), 1);
}

#[test]
fn a_muted_modifier_passes_its_geometry_through() {
    let (mut doc, square, _, _) = square();
    let geometry = SocketRef::new(square, path_object::GEOMETRY.index());
    let shape = (doc.graph().links_into(geometry).iter())
        .find_map(|&id| doc.graph().link_of(id))
        .expect("its shape")
        .from;
    let moved = doc.add_node(transform_geometry::KIND).expect("a transform");
    let shift = Affine::translate(Vector::new(40.0, 0.0));
    doc.apply(Edit::SetInput {
        node: moved,
        index: transform_geometry::TRANSFORM.index(),
        value: Value::Transform(shift),
    })
    .expect("set");
    let mut evaluator = Evaluator::new();
    let own = evaluator.geometry_bounds(&doc, square).expect("a geometry");
    doc.link(
        shape,
        SocketRef::new(moved, transform_geometry::GEOMETRY.index()),
    )
    .expect("linked");
    doc.link(
        SocketRef::new(moved, transform_geometry::RESULT.index()),
        geometry,
    )
    .expect("linked");
    let modified = evaluator.geometry_bounds(&doc, square).expect("a geometry");
    assert!(
        (modified.min.x - own.min.x - 40.0).abs() < 1e-9,
        "{modified:?}"
    );
    ops::set_muted(&mut doc, moved, true).expect("muted");
    assert_eq!(evaluator.geometry_bounds(&doc, square), Some(own));
    assert_eq!(Evaluator::new().geometry_bounds(&doc, square), Some(own));
}

#[test]
fn a_muted_value_gives_nothing_without_an_input_of_its_type_for_evaluation_as_for_the_reader() {
    let (mut doc, square, _, _) = square();
    let space = doc.add_node(transform::KIND).expect("a transform");
    doc.apply(Edit::SetInput {
        node: space,
        index: transform::LOCATION.index(),
        value: Value::Vector(Vector::new(0.0, 25.0)),
    })
    .expect("set");
    doc.link(
        SocketRef::new(space, transform::TRANSFORM.index()),
        SocketRef::new(square, path_object::PARENT.index()),
    )
    .expect("parented");
    let mut evaluator = Evaluator::new();
    let center = |evaluator: &mut Evaluator, doc: &Document| {
        evaluator.bounds(doc, square).expect("drawn").center()
    };
    let lifted = center(&mut evaluator, &doc);
    let world = transforms::world(doc.graph(), square);
    assert!((world.apply(koebi_geom::Point::ORIGIN).y - 25.0).abs() < 1e-9);
    // Muted, the Transform node has no input of its type: the Parent takes nothing, the
    // identity, for evaluation and the static reader alike.
    ops::set_muted(&mut doc, space, true).expect("muted");
    assert_eq!(transforms::world(doc.graph(), square), Affine::IDENTITY);
    let lowered = center(&mut evaluator, &doc);
    assert!(
        (lifted.y - lowered.y - 25.0).abs() < 1e-9,
        "{lifted:?} {lowered:?}"
    );
    assert_eq!(
        Some(lowered),
        Evaluator::new()
            .bounds(&doc, square)
            .map(koebi_geom::Rect::center)
    );
}

#[test]
fn the_document_its_pages_and_objects_cannot_be_muted() {
    let (mut doc, square, _, _) = square();
    let page = ops::pages(&doc).next().expect("a page");
    let output = (doc.graph().nodes())
        .find(|node| node.kind().id() == document::KIND.id)
        .expect("the document's output")
        .id();
    for node in [square, page, output] {
        assert!(!doc.graph().node(node).expect("a node").kind().can_mute());
        assert_eq!(
            ops::set_muted(&mut doc, node, true),
            Err(OpError::WrongKind(node))
        );
        assert_eq!(
            doc.apply(Edit::Mute { node, muted: true }),
            Err(EditError::NotMutable(node))
        );
        assert!(!doc.graph().node(node).expect("a node").is_muted());
    }
    assert_eq!(doc.undo_labels().count(), 0);
}

#[test]
fn a_muted_paint_stays_muted_in_copies_and_files() {
    let (mut doc, square, fill, _) = square();
    ops::set_muted(&mut doc, fill, true).expect("muted");
    let copy = ops::duplicate(&mut doc, &[square], Vector::new(20.0, 0.0)).expect("a copy")[0].copy;
    let muted = |doc: &Document, object: NodeId| -> Vec<bool> {
        ops::paints(doc, object)
            .map(|paint| doc.graph().node(paint).expect("a paint").is_muted())
            .collect()
    };
    assert_eq!(muted(&doc, copy), muted(&doc, square));
    assert!(muted(&doc, copy).contains(&true));
    let mut saved = file::DocumentFile {
        document: doc,
        ..file::DocumentFile::default()
    };
    let (opened, issues) = file::read(&file::write(&saved)).expect("opens");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(
        muted(&opened.document, square),
        muted(&saved.document, square)
    );
    // What a muted stroke would hold, it does not: Line Mark mode puts no mark on it.
    let doc = &mut saved.document;
    let strokes: Vec<NodeId> = ops::mark_strokes(doc, square).collect();
    let top = *strokes.last().expect("a stroke that draws marks");
    ops::set_muted(doc, top, true).expect("muted");
    assert!(!ops::mark_strokes(doc, square).any(|stroke| stroke == top));
}

#[test]
fn a_node_first_evaluated_muted_follows_its_inputs_once_unmuted() {
    let (mut doc, _, fill, _) = square();
    let tint = doc.add_node(color::KIND).expect("a color");
    let passed = color::KIND.pass_through_of(color::COLOR.index()).unwrap();
    doc.link(
        SocketRef::new(tint, passed),
        SocketRef::new(fill, fill::COLOR.index()),
    )
    .expect("linked");
    ops::set_muted(&mut doc, fill, true).expect("muted");
    // Evaluated muted first, then unmuted: what drives its color still reaches it.
    let mut evaluator = Evaluator::new();
    painted(&mut evaluator, &doc);
    ops::set_muted(&mut doc, fill, false).expect("unmuted");
    painted(&mut evaluator, &doc);
    let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    doc.apply(Edit::SetInput {
        node: tint,
        index: color::COLOR.index(),
        value: Value::Color(red),
    })
    .expect("set");
    assert!(painted(&mut evaluator, &doc).contains(&(red, false)));
}

#[test]
fn a_muted_node_s_pass_through_outputs_still_carry_its_inputs() {
    let (mut doc, square, fill, _) = square();
    // Another fill takes the first one's color, which goes on through it muted.
    let other = ops::add_fill(&mut doc, square).expect("a fill");
    let passed = fill::KIND.pass_through_of(fill::COLOR.index()).unwrap();
    doc.link(
        SocketRef::new(fill, passed),
        SocketRef::new(other, fill::COLOR.index()),
    )
    .expect("linked");
    let green = LinearRgba::new(0.0, 1.0, 0.0, 1.0);
    doc.apply(Edit::SetInput {
        node: fill,
        index: fill::COLOR.index(),
        value: Value::Color(green),
    })
    .expect("set");
    ops::set_muted(&mut doc, fill, true).expect("muted");
    // The other fill paints green, the muted one nothing.
    let greens = (painted(&mut Evaluator::new(), &doc).into_iter())
        .filter(|paint| *paint == (green, false))
        .count();
    assert_eq!(greens, 1);
    // So for the static reader: a muted rectangle's size, passed through, places an object.
    let shape = doc.add_node(rectangle::KIND).expect("a rectangle");
    let size = Vector::new(7.0, 3.0);
    doc.apply(Edit::SetInput {
        node: shape,
        index: rectangle::SIZE.index(),
        value: Value::Vector(size),
    })
    .expect("set");
    let passed = rectangle::KIND
        .pass_through_of(rectangle::SIZE.index())
        .unwrap();
    doc.link(
        SocketRef::new(shape, passed),
        SocketRef::new(square, path_object::LOCATION.index()),
    )
    .expect("driven");
    ops::set_muted(&mut doc, shape, true).expect("muted");
    let local = transforms::local(doc.graph(), square).expect("an object");
    assert_eq!(local.location, size);
}

#[test]
fn applying_a_transform_never_bakes_into_a_muted_modifier() {
    let (mut doc, square, _, _) = square();
    ops::set_location(&mut doc, square, Vector::new(15.0, 5.0)).expect("moved");
    let geometry = SocketRef::new(square, path_object::GEOMETRY.index());
    let shape = (doc.graph().links_into(geometry).iter())
        .find_map(|&id| doc.graph().link_of(id))
        .expect("its shape")
        .from;
    let moved = doc.add_node(transform_geometry::KIND).expect("a transform");
    doc.apply(Edit::SetInput {
        node: moved,
        index: transform_geometry::TRANSFORM.index(),
        value: Value::Transform(Affine::translate(Vector::new(40.0, 0.0))),
    })
    .expect("set");
    let into = SocketRef::new(moved, transform_geometry::GEOMETRY.index());
    doc.link(shape, into).expect("linked");
    let out = SocketRef::new(moved, transform_geometry::RESULT.index());
    doc.link(out, geometry).expect("linked");
    let bounds = |doc: &Document| Evaluator::new().bounds(doc, square).expect("drawn");
    let unmuted = bounds(&doc);
    ops::set_muted(&mut doc, moved, true).expect("muted");
    let muted = bounds(&doc);
    // Applied, the location goes into the geometry after the muted node: the square stays
    // where it lies, and where it would lie unmuted.
    ops::apply_transform(&mut doc, square, Apply::Location).expect("applied");
    assert_eq!(bounds(&doc), muted);
    ops::set_muted(&mut doc, moved, false).expect("unmuted");
    let after = bounds(&doc);
    assert!(
        (after.min - unmuted.min).length() < 1e-9 && (after.max - unmuted.max).length() < 1e-9,
        "{after:?} {unmuted:?}"
    );
}

#[test]
fn the_style_of_an_object_is_what_paints_it_muted_paints_left_aside() {
    let (mut doc, square, below, _) = square();
    let above = ops::add_fill(&mut doc, square).expect("a fill");
    let [blue, red] = [
        LinearRgba::new(0.0, 0.0, 1.0, 1.0),
        LinearRgba::new(1.0, 0.0, 0.0, 1.0),
    ];
    for (paint, color) in [(below, blue), (above, red)] {
        doc.apply(Edit::SetInput {
            node: paint,
            index: fill::COLOR.index(),
            value: Value::Color(color),
        })
        .expect("set");
    }
    ops::set_muted(&mut doc, above, true).expect("muted");
    let style = ops::style_of(&doc, square).expect("a path object");
    assert_eq!(style.fill, Some(blue));
    // The fill chip sets the fill that paints, and removes only those.
    let green = LinearRgba::new(0.0, 1.0, 0.0, 1.0);
    ops::set_fill(&mut doc, square, Some(green)).expect("set");
    let color_of = |doc: &Document, paint: NodeId| {
        doc.graph()
            .typed::<fill::Fill>(paint)
            .map(|node| node.get(fill::COLOR))
    };
    assert_eq!(
        (color_of(&doc, below), color_of(&doc, above)),
        (Some(green), Some(red))
    );
    ops::set_fill(&mut doc, square, None).expect("removed");
    assert_eq!(ops::paints(&doc, square).filter(|p| *p == above).count(), 1);
    assert!(doc.graph().node(below).is_none());
    assert_eq!(
        ops::style_of(&doc, square).expect("a path object").fill,
        None
    );
}

#[test]
fn what_gives_something_of_its_own_can_be_muted_not_what_holds_a_stack_or_passes_values() {
    for kind in [
        fill::KIND,
        stroke::KIND,
        pattern_fill::KIND,
        instanced_fill::KIND,
        transform_geometry::KIND,
        rectangle::KIND,
        transform::KIND,
        blend::KIND,
        mask::KIND,
    ] {
        assert!(kind.can_mute(), "{}", kind.id);
    }
    for kind in [
        merge::KIND,
        color::KIND,
        float::KIND,
        vector::KIND,
        preview::KIND,
        document::KIND,
        path_object::KIND,
    ] {
        assert!(!kind.can_mute(), "{}", kind.id);
    }
}
