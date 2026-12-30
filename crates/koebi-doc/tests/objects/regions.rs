//! What paints cover, as geometry: Paint to Geometry, and Object to Geometry of the paints of the
//! object it refers to; and what Geometry Info measures of a geometry, which places objects where
//! the editors' static reader finds them.

use koebi_doc::eval::{Evaluator, Inspection};
use koebi_doc::kinds::{
    fill, geometry_info, group_object, math, object_to_geometry, paint_to_geometry, path_object,
    rectangle, stroke,
};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::{
    Document, Edit, Invalid, LinkStatus, NodeId, ObjectPaints, ObjectSpace, SocketEnum, SocketRef,
    SocketValue, StrokeUnits, Value, transforms,
};
use koebi_geom::{Affine, Anchor, FillRule, Path, Point, Rect, Spline, Subpath, Transform, Vector};

use super::{output, refer, source};

/// A page's stack, and a 10 by 10 square in it painted with a stroke 2 wide alone, its corners
/// sharp: the document, the stack, the square and its stroke.
fn stroked() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let object = ops::add_shape(&mut doc, page.stack, square).expect("a square");
    let filled = source(&doc, object, path_object::PAINTS.index());
    ops::remove_paint(&mut doc, object, filled).expect("no fill");
    let line = ops::add_stroke(&mut doc, object).expect("a stroke");
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(2.0));
    (doc, page.stack, object, line)
}

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    doc.apply(Edit::SetInput { node, index, value })
        .expect("set");
}

fn choose<E: SocketEnum>(doc: &mut Document, node: NodeId, index: usize, chosen: E) {
    set(doc, node, index, Value::Enum(E::KIND, chosen.index()));
}

fn link(doc: &mut Document, from: (NodeId, usize), to: (NodeId, usize)) -> koebi_doc::LinkId {
    let [from, to] = [from, to].map(|(node, index)| SocketRef::new(node, index));
    ops::link_into(doc, &[], from, to, 0).expect("linked")
}

/// A Geometry Info of output `output` of `node`.
fn measured(doc: &mut Document, node: NodeId, output: usize) -> NodeId {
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
fn region_of(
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
fn value(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> Value {
    match output(evaluator, doc, info, index) {
        Inspection::Value(value) => Some(value),
        _ => None,
    }
    .expect("a value")
}

fn number(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> f64 {
    f64::from_value(&value(evaluator, doc, info, index)).expect("a number")
}

fn vector(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> Vector {
    Vector::from_value(&value(evaluator, doc, info, index)).expect("a vector")
}

fn count(evaluator: &mut Evaluator, doc: &Document, info: NodeId, index: usize) -> i64 {
    i64::from_value(&value(evaluator, doc, info, index)).expect("a count")
}

fn area(evaluator: &mut Evaluator, doc: &Document, info: NodeId) -> f64 {
    number(evaluator, doc, info, geometry_info::AREA.index())
}

/// The bounds Geometry Info `info` gives.
fn bounds(evaluator: &mut Evaluator, doc: &Document, info: NodeId) -> Rect {
    let [min, max] = [geometry_info::MIN, geometry_info::MAX]
        .map(|corner| vector(evaluator, doc, info, corner.index()));
    Rect::new(Point::ORIGIN + min, Point::ORIGIN + max)
}

#[track_caller]
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a}, not {b}");
}

#[track_caller]
fn spans(bounds: Rect, min: (f64, f64), max: (f64, f64)) {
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

#[test]
fn geometry_info_measures_a_geometry_and_zero_of_none() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = doc.add_node(rectangle::KIND).expect("a rectangle");
    let size = Value::Vector(Vector::new(6.0, 2.0));
    set(&mut doc, shape, rectangle::SIZE.index(), size);
    let info = measured(&mut doc, shape, 0);
    let mut evaluator = Evaluator::new();
    spans(bounds(&mut evaluator, &doc, info), (-3.0, -1.0), (3.0, 1.0));
    let size = vector(&mut evaluator, &doc, info, geometry_info::SIZE.index());
    assert_eq!(size, Vector::new(6.0, 2.0));
    let center = vector(&mut evaluator, &doc, info, geometry_info::CENTER.index());
    assert_eq!(center, Vector::ZERO);
    near(
        number(&mut evaluator, &doc, info, geometry_info::LENGTH.index()),
        16.0,
    );
    near(area(&mut evaluator, &doc, info), 12.0);
    let [points, subpaths] =
        [geometry_info::POINTS, geometry_info::SUBPATHS].map(koebi_doc::Out::index);
    assert_eq!(count(&mut evaluator, &doc, info, points), 4);
    assert_eq!(count(&mut evaluator, &doc, info, subpaths), 1);
    // The rule matters to the area alone: the rest stays as measured.
    evaluator.reset_stats();
    choose(
        &mut doc,
        info,
        geometry_info::RULE.index(),
        FillRule::EvenOdd,
    );
    near(
        number(&mut evaluator, &doc, info, geometry_info::LENGTH.index()),
        16.0,
    );
    // An open path: both its ends count.
    let corners = [(10.0, 0.0), (13.0, 0.0), (13.0, 4.0)];
    let corners = corners.map(|(x, y)| Point::new(x, y));
    let bent = Path {
        subpaths: vec![Subpath {
            anchors: corners.map(Anchor::corner).to_vec(),
            closed: false,
            spline: Spline::Bezier,
        }],
    };
    let bent = ops::add_shape(&mut doc, page.stack, Shape::Path(bent)).expect("a path");
    let data = source(&doc, bent, path_object::GEOMETRY.index());
    let of_open = measured(&mut doc, data, 0);
    assert_eq!(count(&mut evaluator, &doc, of_open, points), 3);
    near(
        number(&mut evaluator, &doc, of_open, geometry_info::LENGTH.index()),
        7.0,
    );
    near(area(&mut evaluator, &doc, of_open), 6.0);
    // Of nothing, nothing but zeros.
    let empty = doc.add_node(geometry_info::KIND).expect("a Geometry Info");
    for output in geometry_info::KIND.outputs {
        let of_none = self::output(&mut evaluator, &doc, empty, output.index);
        assert!(
            matches!(
                of_none,
                Inspection::Value(Value::Float(0.0) | Value::Int(0) | Value::Vector(Vector::ZERO))
            ),
            "{}: {of_none:?}",
            output.name
        );
    }
}

/// A square a Geometry Info places: at the right of the region of the strokes of the square of
/// [`stroked`], whose stroke is `line`, half as far through a Math node.
fn placed_by_a_measure() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, stack, object, line) = stroked();
    let world = ObjectSpace::World;
    let (_, info) = region_of(&mut doc, object, ObjectPaints::Strokes, world);
    let small = Shape::Rectangle(Vector::new(1.0, 1.0));
    let follower = ops::add_shape(&mut doc, stack, small).expect("a follower");
    let location = (follower, path_object::LOCATION.index());
    link(&mut doc, (info, geometry_info::MAX.index()), location);
    // Turned by the area over a thousand, through a Math node: 0.08.
    let math = doc.add_node(math::KIND).expect("a Math node");
    choose(
        &mut doc,
        math,
        math::OPERATION.index(),
        koebi_doc::MathOp::Divide,
    );
    set(&mut doc, math, math::B.index(), Value::Float(1000.0));
    let area = (info, geometry_info::AREA.index());
    link(&mut doc, area, (math, math::A.index()));
    let rotation = (follower, path_object::ROTATION.index());
    link(&mut doc, (math, math::VALUE.index()), rotation);
    (doc, object, line, follower)
}

#[test]
fn an_object_placed_by_a_measure_is_read_where_it_is_drawn() {
    let (mut doc, object, line, follower) = placed_by_a_measure();
    let mut evaluator = Evaluator::new();
    let agree = |evaluator: &mut Evaluator, doc: &Document, at: Vector, turn: f64| {
        let world = path_object::WORLD.index();
        let drawn = Affine::from_value(&value(evaluator, doc, follower, world));
        let drawn = drawn.expect("a transform");
        let read = transforms::world(doc.graph(), follower);
        assert!(
            transforms::close(read, drawn, 1e-9),
            "{read:?} for {drawn:?}"
        );
        let local = transforms::local(doc.graph(), follower).expect("an object");
        assert!((local.location - at).length() < 1e-6, "{local:?}");
        assert!((local.rotation - turn).abs() < 1e-9, "{local:?}");
    };
    agree(&mut evaluator, &doc, Vector::new(6.0, 6.0), 0.08);
    // As what it measures changes: the stroke, then the object's place.
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    agree(&mut evaluator, &doc, Vector::new(7.0, 7.0), 0.16);
    ops::set_location(&mut doc, object, Vector::new(30.0, 0.0)).expect("moved");
    agree(&mut evaluator, &doc, Vector::new(37.0, 7.0), 0.16);
    assert!(doc.undo());
    agree(&mut evaluator, &doc, Vector::new(7.0, 7.0), 0.16);
    // A copy of the document reads its own.
    let copy = doc.clone();
    ops::set_location(&mut doc, object, Vector::new(-30.0, 0.0)).expect("moved");
    agree(&mut evaluator, &doc, Vector::new(-23.0, 7.0), 0.16);
    agree(&mut Evaluator::new(), &copy, Vector::new(7.0, 7.0), 0.16);
    // Through a node group's use, as outside it.
    let input = SocketRef::new(follower, path_object::LOCATION.index());
    let info = source(&doc, follower, path_object::LOCATION.index());
    let read = transforms::input_value(doc.graph(), input);
    ops::group_nodes(&mut doc, &[], &[info], "Corner").expect("grouped");
    assert_eq!(transforms::input_value(doc.graph(), input), read);
    // The link removed, the object keeps the place it was shown at.
    ops::unlink_input(&mut doc, follower, input.index).expect("unlinked");
    assert_eq!(transforms::input_value(doc.graph(), input), read);
}

#[test]
fn a_group_placed_by_a_measure_of_its_member_closes_a_cycle() {
    let (mut doc, _, object, _) = stroked();
    let group = ops::group(&mut doc, &[object]).expect("a group");
    let location = (group, group_object::LOCATION.index());
    // By a link from the member itself, without a reference: its geometry in the world.
    let info = measured(&mut doc, object, path_object::WORLD_GEOMETRY.index());
    let closing = link(&mut doc, (info, geometry_info::MAX.index()), location);
    let cycle = Some(LinkStatus::Invalid(Invalid::Cycle));
    assert_eq!(doc.graph().status(closing), cycle);
    let mut evaluator = Evaluator::new();
    let drawn = evaluator.bounds(&doc, group).expect("drawn");
    spans(drawn, (-6.0, -6.0), (6.0, 6.0));
    // By a reference to it: refused.
    let region = doc.add_node(object_to_geometry::KIND).expect("a region");
    let of_region = measured(&mut doc, region, object_to_geometry::RESULT.index());
    link(&mut doc, (of_region, geometry_info::MAX.index()), location);
    let input = object_to_geometry::OBJECT.index();
    for referred in [object, group] {
        assert_eq!(
            refer(&mut doc, region, input, Some(referred)),
            Err(OpError::Cycle)
        );
    }
    // In its own space, its geometry does not move with the group: the link is valid.
    let own = measured(&mut doc, object, path_object::LOCAL_GEOMETRY.index());
    let placing = link(&mut doc, (own, geometry_info::MAX.index()), location);
    let status = doc.graph().status(placing);
    assert!(matches!(status, Some(LinkStatus::Valid(_))), "{status:?}");
    let drawn = evaluator.bounds(&doc, group).expect("drawn");
    spans(drawn, (-1.0, -1.0), (11.0, 11.0));
}

#[test]
fn references_are_objects_alone() {
    // What Object to Geometry holds is a reference, as Object Info's: it goes with its object.
    let (mut doc, _, object, _) = stroked();
    let (region, _) = region_of(&mut doc, object, ObjectPaints::Strokes, ObjectSpace::Local);
    let input = SocketRef::new(region, object_to_geometry::OBJECT.index());
    assert_eq!(doc.graph().reference(input), Some(object));
    ops::delete(&mut doc, object).expect("deleted");
    let held = doc.graph().node(region).and_then(|node| node.input(0));
    assert_eq!(held, Some(&Value::Object(None)));
    assert!(doc.undo());
    assert_eq!(doc.graph().reference(input), Some(object));
}
