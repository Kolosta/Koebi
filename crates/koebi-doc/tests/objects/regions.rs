//! What paints cover, as geometry: Paint to Geometry, and Object to Geometry of the paints of the
//! object it refers to.

use std::sync::Arc;

use koebi_doc::eval::{Evaluator, Inspection};
use koebi_doc::kinds::{
    fill, geometry_info, instance_object, math, object_to_geometry, paint_to_geometry, path_object,
    rectangle, stroke, switch,
};
use koebi_doc::ops::{self, Shape, Uncovered};
use koebi_doc::session::NewMark;
use koebi_doc::{
    Document, Edit, Invalid, LinkStatus, NodeId, ObjectPaints, ObjectSpace, Settings, SocketEnum,
    SocketRef, SocketValue, StrokeUnits, Value, transforms,
};
use koebi_geom::{Anchor, FillRule, Path, Point, Rect, Spline, Subpath, Transform, Vector};

use super::{output, refer, source};

/// A page's stack, and a 10 by 10 square in it painted with a stroke 2 wide alone, its corners
/// sharp: the document, the stack, the square and its stroke.
pub(super) fn stroked() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let object = ops::add_shape(&mut doc, page.stack, square).expect("a square");
    let filled = source(&doc, object, path_object::PAINTS.index());
    ops::remove_paint(&mut doc, object, filled).expect("no fill");
    let line = ops::add_stroke(&mut doc, object).expect("a stroke");
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(2.0));
    (doc, page.stack, object, line)
}

pub(super) fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("set");
}

pub(super) fn choose<E: SocketEnum>(doc: &mut Document, node: NodeId, index: usize, chosen: E) {
    set(doc, node, index, Value::Enum(E::KIND, chosen.index()));
}

pub(super) fn link(
    doc: &mut Document,
    from: (NodeId, usize),
    to: (NodeId, usize),
) -> koebi_doc::LinkId {
    let [from, to] = [from, to].map(|(node, index)| SocketRef::new(node, index));
    ops::link_into(doc, &[], from, to, 0).expect("linked")
}

/// An open path through `corners`.
pub(super) fn line_through(corners: &[(f64, f64)]) -> Path {
    let anchors = (corners.iter()).map(|&(x, y)| Anchor::corner(Point::new(x, y)));
    Path {
        subpaths: vec![Subpath {
            anchors: anchors.collect(),
            closed: false,
            spline: Spline::Bezier,
        }],
    }
}

/// A Geometry Info of output `output` of `node`.
pub(super) fn measured(doc: &mut Document, node: NodeId, output: usize) -> NodeId {
    let info = doc.add_node(geometry_info::KIND).expect("a Geometry Info");
    link(doc, (node, output), (info, geometry_info::GEOMETRY.index()));
    info
}

/// What `paint` covers of `object`'s geometry: a Paint to Geometry, and a Geometry Info of it.
fn covered(doc: &mut Document, object: NodeId, paint: NodeId) -> (NodeId, NodeId) {
    let region = doc.add_node(paint_to_geometry::KIND).expect("a region");
    let shape = source(doc, object, path_object::GEOMETRY.index());
    link(
        doc,
        (shape, 0),
        (region, paint_to_geometry::GEOMETRY.index()),
    );
    link(doc, (paint, 0), (region, paint_to_geometry::PAINT.index()));
    let info = measured(doc, region, paint_to_geometry::RESULT.index());
    (region, info)
}

/// What the paints of `object` cover, in `space`: an Object to Geometry, and a Geometry Info.
pub(super) fn region_of(
    doc: &mut Document,
    object: NodeId,
    paints: ObjectPaints,
    space: ObjectSpace,
) -> (NodeId, NodeId) {
    let region = doc.add_node(object_to_geometry::KIND).expect("a region");
    let input = object_to_geometry::OBJECT.index();
    refer(doc, region, input, Some(object)).expect("referred");
    choose(doc, region, object_to_geometry::PAINTS.index(), paints);
    choose(doc, region, object_to_geometry::SPACE.index(), space);
    let info = measured(doc, region, object_to_geometry::RESULT.index());
    (region, info)
}

/// The value output `index` of `info` gives.
pub(super) fn value(
    evaluator: &mut Evaluator,
    doc: &Document,
    info: NodeId,
    index: usize,
) -> Value {
    match output(evaluator, doc, info, index) {
        Inspection::Value(value) => Some(value),
        _ => None,
    }
    .expect("a value")
}

pub(super) fn number(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> f64 {
    f64::from_value(&value(evaluator, doc, info, index)).expect("a number")
}

pub(super) fn vector(
    evaluator: &mut Evaluator,
    doc: &Document,
    info: NodeId,
    index: usize,
) -> Vector {
    Vector::from_value(&value(evaluator, doc, info, index)).expect("a vector")
}

pub(super) fn count(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> i64 {
    i64::from_value(&value(evaluator, doc, info, index)).expect("a count")
}

pub(super) fn area(evaluator: &mut Evaluator, doc: &Document, info: NodeId) -> f64 {
    number(evaluator, doc, info, geometry_info::AREA.index())
}

/// The bounds Geometry Info `info` gives.
pub(super) fn bounds(evaluator: &mut Evaluator, doc: &Document, info: NodeId) -> Rect {
    let [min, max] = [geometry_info::MIN, geometry_info::MAX]
        .map(|corner| vector(evaluator, doc, info, corner.index()));
    Rect::new(Point::ORIGIN + min, Point::ORIGIN + max)
}

#[track_caller]
pub(super) fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a}, not {b}");
}

#[track_caller]
pub(super) fn spans(bounds: Rect, min: (f64, f64), max: (f64, f64)) {
    let expected = Rect::new(Point::new(min.0, min.1), Point::new(max.0, max.1));
    let far = (bounds.min - expected.min).length() + (bounds.max - expected.max).length();
    assert!(far < 1e-6, "{bounds:?}, not {expected:?}");
}

#[test]
fn a_stroke_covers_its_outline_and_follows_its_width() {
    let (mut doc, _, object, line) = stroked();
    let (region, info) = covered(&mut doc, object, line);
    let mut evaluator = Evaluator::new();
    // A frame 12 wide around a hole 8 wide.
    near(area(&mut evaluator, &doc, info), 144.0 - 64.0);
    spans(bounds(&mut evaluator, &doc, info), (-6.0, -6.0), (6.0, 6.0));
    let subpaths = geometry_info::SUBPATHS.index();
    assert_eq!(count(&mut evaluator, &doc, info, subpaths), 2);
    evaluator.reset_stats();
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    near(area(&mut evaluator, &doc, info), 196.0 - 36.0);
    assert_eq!(evaluator.stats.of(paint_to_geometry::KIND.id), 1);
    // A disc on the line, twice as large as it is wide, adds to it.
    let mut mark = NewMark::default().mark(0, 0.125);
    mark.objects[0].size = 200.0;
    ops::add_mark(&mut doc, line, mark).expect("a mark");
    let marked = area(&mut evaluator, &doc, info);
    assert!(marked > 165.0, "{marked}");
    assert!(doc.undo());
    near(area(&mut evaluator, &doc, info), 196.0 - 36.0);
    // Its opacity changes nothing it covers; muted, the node gives the square.
    set(&mut doc, line, stroke::OPACITY.index(), Value::Float(0.2));
    near(area(&mut evaluator, &doc, info), 196.0 - 36.0);
    ops::set_muted(&mut doc, region, true).expect("muted");
    near(area(&mut evaluator, &doc, info), 100.0);
}

#[test]
fn a_fill_covers_what_its_rule_fills() {
    let (mut doc, page) = ops::new_document().expect("a document");
    // A square in a square, wound the same way.
    let square =
        |half: f64| Path::rectangle(Rect::new(Point::new(-half, -half), Point::new(half, half)));
    let mut path = square(5.0);
    path.subpaths.extend(square(2.0).subpaths);
    let object = ops::add_shape(&mut doc, page.stack, Shape::Path(path)).expect("a path");
    let paint = source(&doc, object, path_object::PAINTS.index());
    let (_, info) = covered(&mut doc, object, paint);
    let mut evaluator = Evaluator::new();
    choose(&mut doc, paint, fill::RULE.index(), FillRule::NonZero);
    near(area(&mut evaluator, &doc, info), 100.0);
    choose(&mut doc, paint, fill::RULE.index(), FillRule::EvenOdd);
    near(area(&mut evaluator, &doc, info), 100.0 - 16.0);
    // Its loops say so whatever rule reads them: the hole goes round the other way.
    choose(
        &mut doc,
        info,
        geometry_info::RULE.index(),
        FillRule::EvenOdd,
    );
    near(area(&mut evaluator, &doc, info), 100.0 - 16.0);
}

#[test]
fn paints_whose_region_the_document_does_not_decide_give_none() {
    let (mut doc, stack, object, line) = stroked();
    let (_, info) = covered(&mut doc, object, line);
    let mut evaluator = Evaluator::new();
    near(area(&mut evaluator, &doc, info), 80.0);
    // In the view's pixels, it covers another region at each zoom.
    choose(&mut doc, line, stroke::UNITS.index(), StrokeUnits::Viewport);
    near(area(&mut evaluator, &doc, info), 0.0);
    let motif =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).expect("a motif");
    let pattern = ops::add_pattern_fill(&mut doc, object, motif).expect("a pattern");
    let (region, _) = covered(&mut doc, object, pattern);
    assert_eq!(
        output(
            &mut evaluator,
            &doc,
            region,
            paint_to_geometry::RESULT.index()
        ),
        Inspection::Nothing
    );
}

#[test]
fn a_paint_covering_no_region_says_why() {
    let (mut doc, stack, object, line) = stroked();
    let (region, info) = covered(&mut doc, object, line);
    let paint = SocketRef::new(region, paint_to_geometry::PAINT.index());
    let entering = |doc: &Document, input: SocketRef| doc.graph().links_into(input)[0];
    let why = |doc: &Document| ops::uncovered(doc.graph(), entering(doc, paint));
    assert_eq!(why(&doc), None);
    choose(&mut doc, line, stroke::UNITS.index(), StrokeUnits::Viewport);
    assert_eq!(why(&doc), Some(Uncovered::ViewStroke));
    // Its geometry's link has nothing to say, nor has the stroke's into the object.
    let shape = SocketRef::new(region, paint_to_geometry::GEOMETRY.index());
    let painted = SocketRef::new(object, path_object::PAINTS.index());
    for input in [shape, painted] {
        assert_eq!(
            ops::uncovered(doc.graph(), entering(&doc, input)),
            None,
            "{input:?}"
        );
    }
    // Muted, it paints nothing, whatever its units.
    ops::set_muted(&mut doc, line, true).expect("muted");
    assert_eq!(why(&doc), None);
    ops::set_muted(&mut doc, line, false).expect("unmuted");
    // Through a Switch, what it chooses.
    let motif =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).expect("a motif");
    let pattern = ops::add_pattern_fill(&mut doc, object, motif).expect("a pattern");
    let chosen = doc.add_node(switch::paint::KIND).expect("a Switch");
    let [on, off] = [switch::paint::TRUE.index(), switch::paint::FALSE.index()];
    link(&mut doc, (line, 0), (chosen, off));
    link(&mut doc, (pattern, 0), (chosen, on));
    let output = switch::paint::OUTPUT.index();
    link(&mut doc, (chosen, output), (region, paint.index));
    assert_eq!(why(&doc), Some(Uncovered::ViewStroke));
    set(
        &mut doc,
        chosen,
        switch::paint::SWITCH.index(),
        Value::Bool(true),
    );
    assert_eq!(why(&doc), Some(Uncovered::Picture));
    // Muted, it passes its False on.
    ops::set_muted(&mut doc, chosen, true).expect("muted");
    assert_eq!(why(&doc), Some(Uncovered::ViewStroke));
    let instanced = ops::add_instanced_fill(&mut doc, object).expect("an instanced fill");
    link(&mut doc, (instanced, 0), (region, paint.index));
    assert_eq!(why(&doc), Some(Uncovered::Picture));
    let filled = ops::add_fill(&mut doc, object).expect("a fill");
    link(&mut doc, (filled, 0), (region, paint.index));
    assert_eq!(why(&doc), None);
    // An invalid link says why itself.
    let number = doc.add_node(math::KIND).expect("a number");
    link(&mut doc, (number, 0), (region, paint.index));
    let status = doc.graph().status(entering(&doc, paint));
    assert!(matches!(status, Some(LinkStatus::Invalid(_))));
    assert_eq!(why(&doc), None);
    // So does one closing a cycle: a stroke as wide as the area it covers.
    let width = (line, stroke::WIDTH.index());
    link(&mut doc, (info, geometry_info::AREA.index()), width);
    link(&mut doc, (line, 0), (region, paint.index));
    let status = doc.graph().status(entering(&doc, paint));
    assert_eq!(status, Some(LinkStatus::Invalid(Invalid::Cycle)));
    assert_eq!(why(&doc), None);
}

#[test]
fn regions_overlapping_under_a_mirror_are_united_not_cancelled() {
    // Two squares over the same place, one mirrored: what turns the other way round it would
    // take away from what the first covers.
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = |doc: &mut Document| {
        let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
        ops::add_shape(doc, page.stack, shape).expect("a square")
    };
    let [first, mirrored] = [square(&mut doc), square(&mut doc)];
    let group = ops::group(&mut doc, &[first, mirrored]).expect("a group");
    let mirror = Transform {
        location: Vector::new(5.0, 0.0),
        scale: Vector::new(-1.0, 1.0),
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, mirrored, mirror).expect("mirrored");
    let (_, info) = region_of(&mut doc, group, ObjectPaints::Fills, ObjectSpace::Local);
    near(area(&mut Evaluator::new(), &doc, info), 150.0);
}

#[test]
fn an_object_gives_the_region_of_its_strokes_its_fills_or_both() {
    let (mut doc, _, object, _) = stroked();
    ops::add_fill(&mut doc, object).expect("a fill");
    ops::set_location(&mut doc, object, Vector::new(100.0, 0.0)).expect("moved");
    let (region, info) = region_of(&mut doc, object, ObjectPaints::Strokes, ObjectSpace::Local);
    let mut evaluator = Evaluator::new();
    near(area(&mut evaluator, &doc, info), 80.0);
    spans(bounds(&mut evaluator, &doc, info), (-6.0, -6.0), (6.0, 6.0));
    let paints = object_to_geometry::PAINTS.index();
    choose(&mut doc, region, paints, ObjectPaints::Fills);
    near(area(&mut evaluator, &doc, info), 100.0);
    // United: what both cover counts once, and nothing is left between them.
    choose(&mut doc, region, paints, ObjectPaints::All);
    near(area(&mut evaluator, &doc, info), 144.0);
    let subpaths = geometry_info::SUBPATHS.index();
    assert_eq!(count(&mut evaluator, &doc, info, subpaths), 1);
    // In the world's space, where the object lies, whatever becomes of its place.
    let space = object_to_geometry::SPACE.index();
    choose(&mut doc, region, space, ObjectSpace::World);
    spans(
        bounds(&mut evaluator, &doc, info),
        (94.0, -6.0),
        (106.0, 6.0),
    );
    ops::set_location(&mut doc, object, Vector::new(0.0, 50.0)).expect("moved");
    spans(
        bounds(&mut evaluator, &doc, info),
        (-6.0, 44.0),
        (6.0, 56.0),
    );
    // Of no object, nothing.
    refer(&mut doc, region, object_to_geometry::OBJECT.index(), None).expect("emptied");
    let result = object_to_geometry::RESULT.index();
    assert_eq!(
        output(&mut evaluator, &doc, region, result),
        Inspection::Nothing
    );
}

#[test]
fn an_objects_region_follows_its_paints_muted_changed_and_reordered() {
    let (mut doc, _, object, line) = stroked();
    let filled = ops::add_fill(&mut doc, object).expect("a fill");
    let (_, info) = region_of(&mut doc, object, ObjectPaints::All, ObjectSpace::Local);
    let mut evaluator = Evaluator::new();
    near(area(&mut evaluator, &doc, info), 144.0);
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    near(area(&mut evaluator, &doc, info), 196.0);
    ops::set_muted(&mut doc, line, true).expect("muted");
    near(area(&mut evaluator, &doc, info), 100.0);
    ops::set_muted(&mut doc, line, false).expect("unmuted");
    ops::remove_paint(&mut doc, object, filled).expect("removed");
    near(area(&mut evaluator, &doc, info), 196.0 - 36.0);
    let shape = source(&doc, object, path_object::GEOMETRY.index());
    let size = Value::Vector(Vector::new(20.0, 10.0));
    set(&mut doc, shape, rectangle::SIZE.index(), size);
    near(area(&mut evaluator, &doc, info), 24.0 * 14.0 - 16.0 * 6.0);
    // Hidden, it is read all the same, as its path is.
    ops::set_visible(&mut doc, object, false).expect("hidden");
    near(area(&mut evaluator, &doc, info), 24.0 * 14.0 - 16.0 * 6.0);
}

#[test]
fn what_changes_no_region_computes_none_again() {
    // Two stroked squares in a group: a color, an opacity, the group moved, turned or hidden.
    let (mut doc, stack, first, line) = stroked();
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let second = ops::add_shape(&mut doc, stack, square).expect("another");
    ops::set_location(&mut doc, second, Vector::new(5.0, 3.0)).expect("moved");
    let group = ops::group(&mut doc, &[first, second]).expect("a group");
    let turned = |turn: f64, x: f64| Transform {
        location: Vector::new(x, 7.0),
        rotation: turn,
        scale: Vector::new(1.3, 0.7),
    };
    ops::set_transform(&mut doc, group, turned(0.3, 11.0)).expect("turned");
    let mut evaluator = Evaluator::new();
    let of = [ObjectSpace::Local, ObjectSpace::World]
        .map(|space| region_of(&mut doc, group, ObjectPaints::All, space).1);
    let areas =
        |evaluator: &mut Evaluator, doc: &Document| of.map(|info| area(evaluator, doc, info));
    let before = areas(&mut evaluator, &doc);
    near(before[0] * 1.3 * 0.7, before[1]);
    evaluator.reset_stats();
    set(&mut doc, line, stroke::OPACITY.index(), Value::Float(0.5));
    let red = koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0);
    set(&mut doc, line, stroke::COLOR.index(), Value::Color(red));
    ops::set_transform(&mut doc, group, turned(1.1, -4.0)).expect("turned");
    let after = areas(&mut evaluator, &doc);
    for (after, before) in after.into_iter().zip(before) {
        near(after, before);
    }
    ops::set_visible(&mut doc, group, false).expect("hidden");
    areas(&mut evaluator, &doc);
    assert_eq!(evaluator.stats.regions, 0);
    // A member moved in it: united again, no region of a paint computed again.
    ops::set_location(&mut doc, second, Vector::new(50.0, 3.0)).expect("moved");
    near(areas(&mut evaluator, &doc)[0], 144.0 + 100.0 - 64.0);
    assert_eq!(evaluator.stats.regions, 2);
    // Another width: that stroke's alone, and the whole, for each of the two.
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    evaluator.reset_stats();
    areas(&mut evaluator, &doc);
    assert_eq!(evaluator.stats.regions, 4);
}

#[test]
fn a_hidden_objects_region_follows_what_its_geometry_does_not_show() {
    // A line along x in a hidden group, which draws nothing that would change with it.
    let (mut doc, page) = ops::new_document().expect("a document");
    let line = Shape::Path(line_through(&[(0.0, 0.0), (10.0, 0.0)]));
    let object = ops::add_shape(&mut doc, page.stack, line).expect("a line");
    let paint = ops::add_stroke(&mut doc, object).expect("a stroke");
    set(&mut doc, paint, stroke::WIDTH.index(), Value::Float(2.0));
    let group = ops::group(&mut doc, &[object]).expect("a group");
    ops::set_visible(&mut doc, group, false).expect("hidden");
    let strokes = ObjectPaints::Strokes;
    let (_, info) = region_of(&mut doc, group, strokes, ObjectSpace::World);
    let mut evaluator = Evaluator::new();
    near(area(&mut evaluator, &doc, info), 20.0);
    set(&mut doc, paint, stroke::WIDTH.index(), Value::Float(3.0));
    near(area(&mut evaluator, &doc, info), 30.0);
    // Stretched across itself, the line stays where it is, not what its stroke covers.
    let stretched = Value::Vector(Vector::new(1.0, 2.0));
    set(&mut doc, object, path_object::SCALE.index(), stretched);
    near(area(&mut evaluator, &doc, info), 60.0);
    // Flattened to a point of the world, it still has its shape in its own space.
    let flat = Value::Vector(Vector::ZERO);
    set(&mut doc, object, path_object::SCALE.index(), flat);
    let (_, own) = region_of(&mut doc, object, strokes, ObjectSpace::Local);
    near(area(&mut evaluator, &doc, own), 30.0);
    let data = source(&doc, object, path_object::GEOMETRY.index());
    let longer = line_through(&[(0.0, 0.0), (20.0, 0.0)]);
    doc.apply(Edit::SetSettings {
        node: data,
        settings: Box::new(Settings::Path(Arc::new(longer))),
    })
    .expect("longer");
    near(area(&mut evaluator, &doc, own), 60.0);
    // So has an instance of it, flattened too.
    let instance = ops::duplicate_linked(&mut doc, &[object], Vector::ZERO).expect("an instance");
    let instance = instance[0].copy;
    let flat = Value::Vector(Vector::ZERO);
    set(&mut doc, instance, instance_object::SCALE.index(), flat);
    let (_, own) = region_of(&mut doc, instance, strokes, ObjectSpace::Local);
    near(area(&mut evaluator, &doc, own), 60.0);
}

#[test]
fn a_group_and_an_instance_give_the_regions_of_what_they_show() {
    let (mut doc, stack, object, line) = stroked();
    ops::set_location(&mut doc, object, Vector::new(20.0, 0.0)).expect("moved");
    let other =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).expect("another");
    let group = ops::group(&mut doc, &[object, other]).expect("a group");
    // Mirrored: its loops still turn their inside to the same side.
    let mirrored = Transform {
        location: Vector::new(100.0, 0.0),
        scale: Vector::new(-2.0, 1.0),
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, group, mirrored).expect("mirrored");
    let instance = ops::duplicate_linked(&mut doc, &[object], Vector::new(0.0, 40.0))
        .expect("an instance")[0]
        .copy;
    let mut evaluator = Evaluator::new();
    let (all, world) = (ObjectPaints::All, ObjectSpace::World);
    for (referred, drawn) in [
        // Its two members and the instance, which lies in it too.
        (group, 2.0 * (80.0 + 16.0 + 80.0)),
        (instance, 2.0 * 80.0),
        (object, 2.0 * 80.0),
    ] {
        let (_, info) = region_of(&mut doc, referred, all, world);
        near(area(&mut evaluator, &doc, info), drawn);
        let shown = evaluator.bounds(&doc, referred).expect("drawn");
        let region = bounds(&mut evaluator, &doc, info);
        assert!((shown.center() - region.center()).length() < 1e-6);
        assert!((shown.width() - region.width()).abs() < 1e-6);
        // In its own space, before its place stretches it.
        let (_, own) = region_of(&mut doc, referred, all, ObjectSpace::Local);
        let placed = transforms::world(doc.graph(), referred).determinant();
        near(area(&mut evaluator, &doc, own) * placed.abs(), drawn);
    }
    // What changes the source's paint reaches them all.
    let (_, info) = region_of(&mut doc, instance, all, ObjectSpace::Local);
    near(area(&mut evaluator, &doc, info), 80.0);
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    near(area(&mut evaluator, &doc, info), 160.0);
    assert_eq!(evaluator.programs(&doc), Evaluator::new().programs(&doc));
}
