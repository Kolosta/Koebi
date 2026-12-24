//! Arrays (`kinds::array`): the instancing chain of path objects, between what an object draws
//! and what it shows; where each layout puts its copies, and what keeps them there as the
//! chain changes, as objects are copied, applied, given another origin and saved.

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{
    array, fill, float, offset, path_object, rectangle, transform_geometry, vector,
};
use koebi_doc::ops::{self, Apply, Deviation, OpError, SetOrigin, Shape};
use koebi_doc::{Document, EnumKind, LinkStatus, NodeId, SocketRef, Value};
use koebi_geom::{Affine, Point, Rect, Vector};

/// A document of one page holding squares 10 wide, centered at `places` on the x axis, bottom
/// first.
fn document(places: &[f64]) -> (Document, Vec<NodeId>) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = places
        .iter()
        .map(|&x| {
            let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
            ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
            object
        })
        .collect();
    doc.reset_history();
    (doc, objects)
}

/// The modifiers of `object`, in the order they apply.
fn modifiers(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    ops::modifiers_into(doc, object, &mut out);
    out
}

/// What `object` draws in the world, its bounds.
fn drawn(doc: &Document, object: NodeId) -> Option<Rect> {
    Evaluator::new().bounds(doc, object)
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect::new(Point::new(x0, y0), Point::new(x1, y1))
}

/// Whether `a` is `b` within `tolerance`.
fn near(a: Option<Rect>, b: Rect, tolerance: f64) -> bool {
    a.is_some_and(|a| {
        (a.min.x - b.min.x).abs() <= tolerance
            && (a.min.y - b.min.y).abs() <= tolerance
            && (a.max.x - b.max.x).abs() <= tolerance
            && (a.max.y - b.max.y).abs() <= tolerance
    })
}

/// Sets input `input` of `node`.
fn set(doc: &mut Document, node: NodeId, input: usize, value: Value) {
    ops::set_property(doc, node, input, value).expect("set");
}

/// An Array on `object` laid out as `mode` (its index), `count` copies.
fn array_of(doc: &mut Document, object: NodeId, mode: u32, count: i64) -> NodeId {
    let copies = ops::add_modifier(doc, object, array::KIND).expect("an array");
    let mode = Value::Enum(EnumKind::ArrayMode, mode);
    set(doc, copies, array::MODE.index(), mode);
    set(doc, copies, array::COUNT.index(), Value::Int(count));
    copies
}

const TRANSFORM: u32 = 0;
const LINE: u32 = 1;
const CIRCLE: u32 = 2;

/// A line of `count` copies of `object`, `step` apart.
fn line_of(doc: &mut Document, object: NodeId, step: Vector, count: i64) -> NodeId {
    let copies = array_of(doc, object, LINE, count);
    let offset = Value::Enum(EnumKind::ArrayLine, 1);
    set(doc, copies, array::LINE.index(), offset);
    set(doc, copies, array::OFFSET.index(), Value::Vector(step));
    copies
}

/// The node feeding input `input`.
fn feeding(doc: &Document, input: SocketRef) -> Option<SocketRef> {
    let id = doc.graph().links_into(input).first()?;
    doc.graph().link_of(*id).map(|link| link.from)
}

fn arranged(object: NodeId) -> SocketRef {
    SocketRef::new(object, path_object::ARRANGED.index())
}

fn drawing(object: NodeId) -> SocketRef {
    SocketRef::new(object, path_object::DRAWING.index())
}

#[test]
fn an_array_copies_what_its_object_draws_after_its_geometry_modifiers() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    let copies = ops::add_modifier(&mut doc, object, array::KIND).expect("added");
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    // The geometry chain applies first, wherever its modifiers were added.
    assert_eq!(modifiers(&doc, object), [moved, grown, copies]);
    assert_eq!(doc.undo_labels().last(), Some("Add Modifier"));
    // The Array copies the object's drawing into what it shows: no cycle.
    assert_eq!(
        feeding(&doc, SocketRef::new(copies, array::LAYER.index())),
        Some(drawing(object))
    );
    assert_eq!(
        feeding(&doc, arranged(object)),
        Some(SocketRef::new(copies, array::RESULT.index()))
    );
    assert!(
        (doc.graph().links())
            .all(|link| matches!(doc.graph().status(link.id), Some(LinkStatus::Valid(_))))
    );
    assert_eq!(ops::customization(&doc, object), []);
    assert_eq!(ops::type_of(&doc, object), Some(rectangle::KIND.id));
    // By default three copies, each just past the one before; the Offset grew the square by 5.
    assert!(near(
        drawn(&doc, object),
        rect(-10.0, -10.0, 50.0, 10.0),
        1e-6
    ));
}

#[test]
fn each_layout_puts_its_copies_in_the_object_s_space() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    assert!(near(drawn(&doc, object), rect(-5.0, -5.0, 45.0, 5.0), 1e-9));
    // Up to an end: the copies spread evenly from the original to it.
    let endpoint = Value::Enum(EnumKind::ArrayLine, 2);
    set(&mut doc, copies, array::LINE.index(), endpoint);
    let end = Value::Vector(Vector::new(30.0, 10.0));
    set(&mut doc, copies, array::END.index(), end);
    assert!(near(
        drawn(&doc, object),
        rect(-5.0, -5.0, 35.0, 15.0),
        1e-9
    ));
    // Each copy the one before moved by a step.
    let mode = Value::Enum(EnumKind::ArrayMode, TRANSFORM);
    set(&mut doc, copies, array::MODE.index(), mode);
    let step = Value::Transform(Affine::translate(Vector::new(0.0, 20.0)));
    set(&mut doc, copies, array::STEP.index(), step);
    assert!(near(drawn(&doc, object), rect(-5.0, -5.0, 5.0, 45.0), 1e-9));
    // Round a circle about the origin.
    let mode = Value::Enum(EnumKind::ArrayMode, CIRCLE);
    set(&mut doc, copies, array::MODE.index(), mode);
    set(&mut doc, copies, array::COUNT.index(), Value::Int(4));
    set(&mut doc, copies, array::RADIUS.index(), Value::Float(20.0));
    set(&mut doc, copies, array::ALIGN.index(), Value::Bool(false));
    assert!(near(
        drawn(&doc, object),
        rect(-25.0, -25.0, 25.0, 25.0),
        1e-9
    ));
    // In the object's space: turned a quarter, the line of copies turns with it.
    let line = Value::Enum(EnumKind::ArrayMode, LINE);
    set(&mut doc, copies, array::MODE.index(), line);
    let offset = Value::Enum(EnumKind::ArrayLine, 1);
    set(&mut doc, copies, array::LINE.index(), offset);
    set(&mut doc, copies, array::COUNT.index(), Value::Int(2));
    let turn = Value::Float(core::f64::consts::FRAC_PI_2);
    set(&mut doc, object, path_object::ROTATION.index(), turn);
    assert!(near(drawn(&doc, object), rect(-5.0, -5.0, 5.0, 25.0), 1e-9));
}

#[test]
fn arrays_nest_and_every_copy_is_the_object_s() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    line_of(&mut doc, object, Vector::new(0.0, 20.0), 2);
    assert!(near(
        drawn(&doc, object),
        rect(-5.0, -5.0, 45.0, 25.0),
        1e-9
    ));
    // Six copies, each drawn as the object's: picking one finds it.
    let mut evaluator = Evaluator::new();
    let program = &evaluator.programs(&doc)[0];
    let draws: Vec<_> = (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw.object),
            _ => None,
        })
        .collect();
    assert_eq!(draws, [Some(object); 6]);
}

#[test]
fn a_muted_or_removed_array_shows_the_drawing_alone() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let first = line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    let second = line_of(&mut doc, object, Vector::new(0.0, 20.0), 2);
    ops::set_muted(&mut doc, first, true).expect("muted");
    assert!(near(drawn(&doc, object), rect(-5.0, -5.0, 5.0, 25.0), 1e-9));
    ops::set_muted(&mut doc, first, false).expect("unmuted");
    // Taken out, the next copies the drawing.
    ops::remove_modifier(&mut doc, object, first).expect("removed");
    assert_eq!(modifiers(&doc, object), [second]);
    assert_eq!(
        feeding(&doc, SocketRef::new(second, array::LAYER.index())),
        Some(drawing(object))
    );
    // The last one out, the object shows its drawing through no link.
    ops::remove_modifier(&mut doc, object, second).expect("removed");
    assert_eq!(modifiers(&doc, object), []);
    assert_eq!(doc.graph().links_into(arranged(object)), []);
    assert!(doc.graph().links_from(drawing(object)).next().is_none());
    assert_eq!(ops::customization(&doc, object), []);
    assert!(near(drawn(&doc, object), rect(-5.0, -5.0, 5.0, 5.0), 1e-9));
    assert!(doc.undo());
    assert_eq!(modifiers(&doc, object), [second]);
}

#[test]
fn modifiers_move_within_their_own_chain() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    let a = line_of(&mut doc, object, Vector::new(20.0, 0.0), 2);
    let b = line_of(&mut doc, object, Vector::new(0.0, 20.0), 2);
    // Past its chain, a geometry modifier ends at its end; before it, an Array at its start.
    ops::move_modifier(&mut doc, object, moved, 3).expect("moved");
    assert_eq!(modifiers(&doc, object), [grown, moved, a, b]);
    ops::move_modifier(&mut doc, object, b, 0).expect("moved");
    assert_eq!(modifiers(&doc, object), [grown, moved, b, a]);
    assert_eq!(
        feeding(&doc, SocketRef::new(b, array::LAYER.index())),
        Some(drawing(object))
    );
    assert_eq!(ops::customization(&doc, object), []);
    assert_eq!(doc.undo_labels().last(), Some("Move Modifier"));
}

#[test]
fn the_cluster_of_an_arrayed_object_is_canonical_and_reset_mends_it() {
    let (mut doc, objects) = document(&[0.0, 40.0]);
    let [object, other] = objects[..] else {
        unreachable!()
    };
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 2);
    assert_eq!(ops::customization(&doc, object), []);
    // Its layer empty: Reset copies the drawing again.
    let into = SocketRef::new(copies, array::LAYER.index());
    let id = doc.graph().links_into(into)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    assert_eq!(ops::customization(&doc, object), [Deviation::Missing(into)]);
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(feeding(&doc, into), Some(drawing(object)));
    // Another object's drawing: dropped for its own.
    let id = doc.graph().links_into(into)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    doc.link(drawing(other), into).expect("linked");
    assert!(matches!(
        ops::customization(&doc, object)[..],
        [Deviation::Foreign(_)]
    ));
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(feeding(&doc, into), Some(drawing(object)));
    assert_eq!(ops::customization(&doc, object), []);
    // Its drawing straight into what it shows shows nothing more: no operation's.
    ops::remove_modifier(&mut doc, object, copies).expect("removed");
    doc.link(drawing(object), arranged(object)).expect("linked");
    assert!(matches!(
        ops::customization(&doc, object)[..],
        [Deviation::Foreign(_)]
    ));
    ops::reset_to_automatic(&mut doc, &[object]).expect("reset");
    assert_eq!(doc.graph().links_into(arranged(object)), []);
}

#[test]
fn a_copy_takes_its_arrays_and_an_instance_shows_them() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    let shift = Vector::new(0.0, 100.0);
    let copy = ops::duplicate(&mut doc, &[object], shift).expect("duplicated")[0].copy;
    let [own] = modifiers(&doc, copy)[..] else {
        panic!("one array")
    };
    assert_ne!(own, copies);
    assert_eq!(
        feeding(&doc, SocketRef::new(own, array::LAYER.index())),
        Some(drawing(copy))
    );
    assert_eq!(ops::customization(&doc, copy), []);
    assert!(near(drawn(&doc, copy), rect(-5.0, 95.0, 45.0, 105.0), 1e-9));
    // Linked, the instance shows its source's copies; its own cluster holds none.
    let linked = ops::duplicate_linked(&mut doc, &[object], shift).expect("linked")[0].copy;
    assert!(near(
        drawn(&doc, linked),
        rect(-5.0, 95.0, 45.0, 105.0),
        1e-9
    ));
    assert_eq!(ops::customization(&doc, linked), []);
}

#[test]
fn applying_a_transform_keeps_the_copies_where_they_lie() {
    let (mut doc, objects) = document(&[0.0, 100.0, 200.0]);
    let [stepped, lined, relative] = objects[..] else {
        unreachable!()
    };
    let step = array_of(&mut doc, stepped, TRANSFORM, 3);
    let turned = Affine::translate(Vector::new(20.0, 0.0)) * Affine::rotate(0.3);
    set(
        &mut doc,
        step,
        array::STEP.index(),
        Value::Transform(turned),
    );
    line_of(&mut doc, lined, Vector::new(20.0, 5.0), 3);
    array_of(&mut doc, relative, LINE, 3);
    let placements = [
        (stepped, Vector::new(2.0, 1.0), 0.4, Apply::All),
        (lined, Vector::new(2.0, 2.0), 0.4, Apply::All),
        (relative, Vector::new(2.0, 1.0), 0.0, Apply::Scale),
    ];
    for (object, scale, rotation, what) in placements {
        set(
            &mut doc,
            object,
            path_object::SCALE.index(),
            Value::Vector(scale),
        );
        set(
            &mut doc,
            object,
            path_object::ROTATION.index(),
            Value::Float(rotation),
        );
        let before = drawn(&doc, object).expect("drawn");
        let unkept = ops::apply_transform(&mut doc, object, what).expect("applied");
        assert_eq!(unkept.arrays, 0, "{object:?}");
        assert!(near(drawn(&doc, object), before, 1e-6), "{object:?}");
    }
    // A circle does not start where a turn puts its first copy: its copies change, and it is
    // told.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    array_of(&mut doc, object, CIRCLE, 4);
    set(
        &mut doc,
        object,
        path_object::ROTATION.index(),
        Value::Float(0.5),
    );
    let unkept = ops::apply_transform(&mut doc, object, Apply::Rotation).expect("applied");
    assert_eq!(unkept.arrays, 1);
}

#[test]
fn a_new_origin_keeps_a_circle_s_copies_but_those_it_turns() {
    for (align, unkept) in [(false, 0), (true, 1)] {
        let (mut doc, objects) = document(&[0.0]);
        let object = objects[0];
        let copies = array_of(&mut doc, object, CIRCLE, 4);
        set(&mut doc, copies, array::ALIGN.index(), Value::Bool(align));
        let before = drawn(&doc, object).expect("drawn");
        let mut evaluator = Evaluator::new();
        let to = SetOrigin::ToPoint(Point::new(30.0, 10.0));
        let left = ops::set_origin(&mut doc, &mut evaluator, object, to).expect("set");
        assert_eq!(left.arrays, unkept, "aligned: {align}");
        if unkept == 0 {
            assert!(near(drawn(&doc, object), before, 1e-6));
        }
    }
}

#[test]
fn applying_leaves_as_they_were_arrays_others_show_or_links_drive() {
    let (mut doc, objects) = document(&[0.0, 100.0]);
    let [object, other] = objects[..] else {
        unreachable!()
    };
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 2);
    set(
        &mut doc,
        object,
        path_object::SCALE.index(),
        Value::Vector(Vector::new(2.0, 2.0)),
    );
    // Another object shows its copies too.
    let result = SocketRef::new(copies, array::RESULT.index());
    doc.link(result, arranged(other)).expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Shared)
    );
    let id = doc.graph().links_into(arranged(other))[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    // A Vector node drives its offset.
    let number = doc.add_node(vector::KIND).expect("a vector");
    let driven = SocketRef::new(copies, array::OFFSET.index());
    doc.link(SocketRef::new(number, vector::VALUE.index()), driven)
        .expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Driven)
    );
}

#[test]
fn arrays_are_saved_with_the_document() {
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = array_of(&mut doc, object, CIRCLE, 5);
    let arc = Value::Enum(EnumKind::ArraySpread, 1);
    set(&mut doc, copies, array::SPREAD.index(), arc);
    let saved = DocumentFile {
        document: doc,
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    };
    let (opened, issues) = file::read(&file::write(&saved)).expect("opened");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(
        drawn(&opened.document, object),
        drawn(&saved.document, object)
    );
}

#[test]
fn an_evaluator_kept_between_changes_shows_an_array_as_it_changes() {
    // Its instance shows its copies through its local layer, which the array's changes reach.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    let shift = Vector::new(0.0, 100.0);
    let linked = ops::duplicate_linked(&mut doc, &[object], shift).expect("linked")[0].copy;
    let mut evaluator = Evaluator::new();
    let row = |count: f64, y: f64| rect(-5.0, y - 5.0, 20.0 * count - 15.0, y + 5.0);
    assert!(near(evaluator.bounds(&doc, linked), row(3.0, 100.0), 1e-9));
    assert!(near(evaluator.bounds(&doc, object), row(3.0, 0.0), 1e-9));
    set(&mut doc, copies, array::COUNT.index(), Value::Int(5));
    assert!(near(evaluator.bounds(&doc, linked), row(5.0, 100.0), 1e-9));
    assert!(near(evaluator.bounds(&doc, object), row(5.0, 0.0), 1e-9));
}

/// The outlines `evaluator` draws for `doc`'s first page, bottom first.
fn outlines(
    evaluator: &mut Evaluator,
    doc: &Document,
) -> Vec<std::sync::Arc<koebi_geom::Contours>> {
    let program = std::sync::Arc::clone(&evaluator.programs(doc)[0]);
    (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(std::sync::Arc::clone(&draw.outline)),
            _ => None,
        })
        .collect()
}

#[test]
fn nested_arrays_keep_their_copies_outlines_as_a_paint_changes() {
    // A grid: the copies of the second Array's copies are not the first's.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    line_of(&mut doc, object, Vector::new(20.0, 0.0), 3);
    line_of(&mut doc, object, Vector::new(0.0, 20.0), 3);
    let mut evaluator = Evaluator::new();
    let before = outlines(&mut evaluator, &doc);
    assert_eq!(before.len(), 9);
    let paint = ops::paints(&doc, object).next().expect("a fill");
    let red = Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0));
    set(&mut doc, paint, fill::COLOR.index(), red);
    let after = outlines(&mut evaluator, &doc);
    assert_eq!(after.len(), 9);
    for (at, (before, after)) in before.iter().zip(&after).enumerate() {
        assert!(
            std::sync::Arc::ptr_eq(before, after),
            "copy {at} placed again"
        );
    }
}

#[test]
fn a_count_below_one_lays_out_one_and_arrays_of_arrays_stay_within_bounds() {
    // Round a circle, one copy lies on it, at its start.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = array_of(&mut doc, object, CIRCLE, 0);
    assert!(near(
        drawn(&doc, object),
        rect(95.0, -5.0, 105.0, 5.0),
        1e-9
    ));
    set(&mut doc, copies, array::COUNT.index(), Value::Int(-4));
    assert!(near(
        drawn(&doc, object),
        rect(95.0, -5.0, 105.0, 5.0),
        1e-9
    ));
    // Ten thousand copies of ten thousand copies: the second lays out fewer.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    line_of(&mut doc, object, Vector::new(20.0, 0.0), 10_000);
    line_of(&mut doc, object, Vector::new(0.0, 20.0), 10_000);
    let draws = outlines(&mut Evaluator::new(), &doc).len();
    assert!((10_000..=1_000_000).contains(&draws), "{draws} draws");
}

#[test]
fn a_kept_evaluator_forgets_the_copies_an_array_no_longer_lays_out() {
    // Fewer copies: those it no longer lays out are let go at once, the others kept.
    let (mut doc, objects) = document(&[0.0]);
    let object = objects[0];
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 4);
    let mut evaluator = Evaluator::new();
    let four = outlines(&mut evaluator, &doc);
    let (second, last) = (
        std::sync::Arc::downgrade(&four[1]),
        std::sync::Arc::downgrade(&four[3]),
    );
    drop(four);
    set(&mut doc, copies, array::COUNT.index(), Value::Int(2));
    let two = outlines(&mut evaluator, &doc);
    assert!(
        second
            .upgrade()
            .is_some_and(|kept| std::sync::Arc::ptr_eq(&kept, &two[1]))
    );
    assert!(
        last.upgrade().is_none(),
        "a copy no longer laid out is kept"
    );
}

#[test]
fn applying_leaves_an_object_as_it_was_when_links_drive_its_layout_or_others_read_its_drawing() {
    // A link drives how much each copy turns: its stored value tells nothing.
    let (mut doc, objects) = document(&[0.0, 100.0]);
    let [object, other] = objects[..] else {
        unreachable!()
    };
    let copies = line_of(&mut doc, object, Vector::new(20.0, 0.0), 2);
    let scale = Value::Vector(Vector::new(2.0, 2.0));
    set(&mut doc, object, path_object::SCALE.index(), scale.clone());
    let number = doc.add_node(float::KIND).expect("a float");
    let spin = SocketRef::new(copies, array::SPIN.index());
    doc.link(SocketRef::new(number, float::VALUE.index()), spin)
        .expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Driven)
    );
    let id = doc.graph().links_into(spin)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    // Another object's Array copies its drawing: what it shows would change.
    let theirs = ops::add_modifier(&mut doc, other, array::KIND).expect("an array");
    let into = SocketRef::new(theirs, array::LAYER.index());
    let id = doc.graph().links_into(into)[0];
    doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
    doc.link(drawing(object), into).expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, object, Apply::Scale),
        Err(OpError::Shared)
    );
    // Nor can the other follow: what it copies does not move with it.
    set(&mut doc, other, path_object::SCALE.index(), scale);
    assert_eq!(
        ops::apply_transform(&mut doc, other, Apply::Scale),
        Err(OpError::Shared)
    );
}
