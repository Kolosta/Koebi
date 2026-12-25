//! Set Origin and Apply: what each moves into what an object holds, the object looking the
//! same, its children, its instances and the patterns showing it kept where they lie, each step
//! undone to the document it changed; what cannot follow is refused or counted.

use std::sync::Arc;

use koebi_doc::eval::{Evaluator, Lattice, Step};
use koebi_doc::kinds::{
    ellipse, float, group_object as g, instanced_fill, path_object as o, pattern_fill, polygon,
    rectangle, stroke, transform_geometry, vector,
};
use koebi_doc::marks::StrokeSettings;
use koebi_doc::ops::{self, Apply, OpError, SetOrigin, Shape, Unkept};
use koebi_doc::transforms::{self, close};
use koebi_doc::{
    Collections, Document, Edit, Graph, NodeId, PatternAnchor, Settings, SocketRef, SocketValue,
    StrokeAlign, StrokeUnits, Value,
};
use koebi_geom::{Affine, Anchor, Contours, Dashes, Path, Point, Rect, Subpath, Vector};

fn set(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    ops::set_property(doc, node, index, value).expect("an input of the node");
}

/// Places `object` at `location`, turned by `rotation`, scaled by `scale`.
fn place(
    doc: &mut Document,
    object: NodeId,
    location: (f64, f64),
    rotation: f64,
    scale: (f64, f64),
) {
    let sockets = [o::LOCATION.index(), o::ROTATION.index(), o::SCALE.index()];
    set(
        doc,
        object,
        sockets[0],
        Value::Vector(Vector::new(location.0, location.1)),
    );
    set(doc, object, sockets[1], Value::Float(rotation));
    set(
        doc,
        object,
        sockets[2],
        Value::Vector(Vector::new(scale.0, scale.1)),
    );
}

/// A triangle off its origin: its bounds' center at (20, 10).
fn triangle() -> Path {
    let corners = [(10.0, 0.0), (30.0, 0.0), (20.0, 20.0)];
    Path {
        subpaths: vec![Subpath {
            anchors: corners
                .iter()
                .map(|&(x, y)| Anchor::corner(Point::new(x, y)))
                .collect(),
            closed: true,
            ..Subpath::default()
        }],
    }
}

fn content(doc: &Document) -> (Graph, Collections) {
    let (graph, collections, ..) = doc.content();
    (graph.clone(), collections.clone())
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

fn origin(doc: &Document, object: NodeId) -> Point {
    world(doc, object) * Point::ORIGIN
}

fn set_origin(doc: &mut Document, object: NodeId, how: SetOrigin) -> Result<Unkept, OpError> {
    ops::set_origin(doc, &mut Evaluator::new(), object, how)
}

/// What `object` shows in the world: the outlines it fills, in order (a stroke's among them,
/// those in the view's pixels by their lines), and the lattices of its patterns.
#[derive(Debug)]
struct Look {
    outlines: Vec<Contours>,
    lattices: Vec<Lattice>,
    /// The regions the patterns fill: motifs whose points lie there are drawn.
    regions: Vec<Rect>,
}

fn look(doc: &Document, object: NodeId) -> Look {
    let mut evaluator = Evaluator::new();
    let mut look = Look {
        outlines: Vec::new(),
        lattices: Vec::new(),
        regions: Vec::new(),
    };
    for program in evaluator.programs(doc) {
        for step in program.steps() {
            match step {
                Step::Draw(draw) if draw.object == Some(object) => {
                    look.outlines.push((*draw.outline).clone());
                }
                Step::ViewStroke(line) if line.object == Some(object) => {
                    look.outlines.push((*line.geometry).clone());
                }
                Step::Pattern {
                    object: Some(of),
                    lattice,
                    bounds,
                    ..
                } if *of == object => {
                    look.lattices.push(*lattice);
                    look.regions.push(*bounds);
                }
                _ => {}
            }
        }
    }
    look
}

/// Whether every point of `a`'s segments, sampled, lies on `b`'s.
fn runs_on(a: &Contours, b: &Contours) -> bool {
    a.contours()
        .iter()
        .flat_map(koebi_geom::Contour::segments)
        .all(|segment| (0..=8).all(|i| b.distance(segment.eval(f64::from(i) / 8.0)) < 1e-7))
}

/// Whether `a` and `b` show the same: their outlines run where each other's do, their lattices
/// lie and map their motifs alike over the same regions.
fn same_look(a: &Look, b: &Look) -> bool {
    let near_vector = |a: Vector, b: Vector| (a - b).length() < 1e-9;
    a.outlines.len() == b.outlines.len()
        && a.lattices.len() == b.lattices.len()
        && (!a.outlines.is_empty() || !a.lattices.is_empty())
        && a.outlines
            .iter()
            .zip(&b.outlines)
            .all(|(a, b)| runs_on(a, b) && runs_on(b, a))
        && a.regions.len() == b.regions.len()
        && a.regions
            .iter()
            .zip(&b.regions)
            .all(|(a, b)| near(a.min, b.min) && near(a.max, b.max))
        && a.lattices.iter().zip(&b.lattices).all(|(a, b)| {
            near(a.origin, b.origin)
                && near_vector(a.a, b.a)
                && near_vector(a.b, b.b)
                && close(a.motif, b.motif, 1e-9)
        })
}

fn geometry_center(doc: &Document, object: NodeId) -> Point {
    let bounds = Evaluator::new().geometry_bounds(doc, object);
    bounds.expect("a geometry").center()
}

fn near(a: Point, b: Point) -> bool {
    (a - b).length() < 1e-9
}

/// The node that makes `object`'s geometry.
fn geometry(doc: &Document, object: NodeId) -> NodeId {
    let graph = doc.graph();
    let links = graph.links_into(SocketRef::new(object, o::GEOMETRY.index()));
    graph.link_of(links[0]).expect("a geometry").from.node
}

fn kind_of(doc: &Document, node: NodeId) -> String {
    let kind = doc.graph().node(node).expect("a node").kind();
    kind.id().to_owned()
}

fn input(doc: &Document, node: NodeId, index: usize) -> Value {
    let node = doc.graph().node(node).expect("a node");
    node.input(index).expect("an input").clone()
}

/// A value node holding `value` (a number or a vector), linked into input `index` of `node`.
fn drive(doc: &mut Document, node: NodeId, index: usize, value: Value) {
    let kind = match value {
        Value::Vector(_) => vector::KIND,
        _ => float::KIND,
    };
    let held = doc.add_node(kind).expect("added");
    set(doc, held, 0, value);
    let to = SocketRef::new(node, index);
    doc.link(SocketRef::new(held, 0), to).expect("linked");
}

/// A page with a turned, stretched triangle and a child parented to it.
fn triangle_and_child() -> (Document, NodeId, NodeId) {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let object = ops::add_shape(&mut doc, stack, Shape::Path(triangle())).expect("a path");
    place(&mut doc, object, (100.0, 50.0), 0.4, (2.0, 1.0));
    let child =
        ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(3.0, 2.0))).expect("an ellipse");
    place(&mut doc, child, (140.0, 80.0), -0.2, (1.0, 1.5));
    ops::parent(&mut doc, child, object).expect("parented");
    (doc, object, child)
}

#[test]
fn origin_to_geometry_moves_the_origin_alone_into_the_path() {
    let (mut doc, object, child) = triangle_and_child();
    let before = content(&doc);
    let (looks, child_world) = (look(&doc, object), world(&doc, child));
    let center = world(&doc, object) * Point::new(20.0, 10.0);
    set_origin(&mut doc, object, SetOrigin::ToGeometry).expect("set");
    assert!(near(origin(&doc, object), center));
    assert!(near(geometry_center(&doc, object), Point::ORIGIN));
    assert!(same_look(&look(&doc, object), &looks));
    assert!(close(world(&doc, child), child_world, 1e-9));
    // Its points moved: Edit mode still edits its path.
    assert!(ops::path_of(&doc, object).is_some());
    assert_eq!(doc.undo_labels().last(), Some("Origin to geometry"));
    // Again, nothing to move: no step.
    let steps = doc.undo_labels().count();
    set_origin(&mut doc, object, SetOrigin::ToGeometry).expect("set");
    assert_eq!(doc.undo_labels().count(), steps);
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn geometry_to_origin_moves_the_object_and_leaves_its_children() {
    let (mut doc, object, child) = triangle_and_child();
    let before = content(&doc);
    let (at, child_world) = (origin(&doc, object), world(&doc, child));
    set_origin(&mut doc, object, SetOrigin::GeometryToOrigin).expect("set");
    assert!(near(origin(&doc, object), at));
    assert!(near(geometry_center(&doc, object), Point::ORIGIN));
    assert!(close(world(&doc, child), child_world, 1e-9));
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn origin_to_a_point_puts_it_there_the_object_staying() {
    let (mut doc, object, child) = triangle_and_child();
    let (looks, child_world) = (look(&doc, object), world(&doc, child));
    let cursor = Point::new(-30.0, 12.5);
    set_origin(&mut doc, object, SetOrigin::ToPoint(cursor)).expect("set");
    assert!(near(origin(&doc, object), cursor));
    assert!(same_look(&look(&doc, object), &looks));
    assert!(close(world(&doc, child), child_world, 1e-9));
    // The same transform about the new origin: turned and stretched as before.
    let local = transforms::local(doc.graph(), object).expect("an object");
    assert_eq!((local.rotation, local.scale), (0.4, Vector::new(2.0, 1.0)));
}

#[test]
fn a_group_s_origin_goes_to_the_center_of_what_its_members_show_and_back() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = Shape::Rectangle(Vector::new(10.0, 10.0));
    let a = ops::add_shape(&mut doc, stack, square.clone()).unwrap();
    let b = ops::add_shape(&mut doc, stack, square).unwrap();
    place(&mut doc, a, (20.0, 20.0), 0.0, (1.0, 1.0));
    place(&mut doc, b, (60.0, 40.0), 0.0, (1.0, 1.0));
    let group = ops::group(&mut doc, &[a, b]).expect("a group");
    set(&mut doc, group, g::ROTATION.index(), Value::Float(0.3));
    let members = [world(&doc, a), world(&doc, b)];
    let center = Evaluator::new()
        .bounds(&doc, group)
        .expect("shown")
        .center();
    // Elsewhere, then back to the center.
    set_origin(&mut doc, group, SetOrigin::ToPoint(Point::new(0.0, 0.0))).expect("set");
    assert!(near(origin(&doc, group), Point::ORIGIN));
    set_origin(&mut doc, group, SetOrigin::ToGeometry).expect("set");
    assert!(near(origin(&doc, group), center));
    for (member, before) in [a, b].into_iter().zip(members) {
        assert!(close(world(&doc, member), before, 1e-9));
    }
    // Its members brought onto its origin, wherever it lies.
    let away = Point::new(200.0, 100.0);
    set_origin(&mut doc, group, SetOrigin::ToPoint(away)).expect("set");
    set_origin(&mut doc, group, SetOrigin::GeometryToOrigin).expect("set");
    assert!(near(origin(&doc, group), away));
    let shown = Evaluator::new().bounds(&doc, group).expect("shown");
    assert!(near(shown.center(), away));
}

#[test]
fn applying_a_scale_sizes_shapes_and_strokes_and_keeps_their_look() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 6.0))).unwrap();
    set(
        &mut doc,
        square,
        o::SCALE.index(),
        Value::Vector(Vector::new(2.0, 2.0)),
    );
    set(&mut doc, square, o::ROTATION.index(), Value::Float(0.3));
    let line = ops::add_stroke(&mut doc, square).expect("a stroke");
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(3.0));
    set(&mut doc, line, stroke::TAPER.index(), Value::Float(2.0));
    // A stroke in the view's pixels keeps its width.
    let pixels = ops::add_stroke(&mut doc, square).expect("a stroke");
    set(
        &mut doc,
        pixels,
        stroke::UNITS.index(),
        StrokeUnits::Viewport.into_value(),
    );
    set(&mut doc, pixels, stroke::WIDTH.index(), Value::Float(1.0));
    let before = content(&doc);
    let (looks, nodes) = (look(&doc, square), doc.graph().nodes().count());
    let unkept = ops::apply_transform(&mut doc, square, Apply::Scale).expect("applied");
    assert_eq!(unkept, Unkept::default());
    let source = geometry(&doc, square);
    assert_eq!(
        doc.graph().nodes().count(),
        nodes,
        "no Transform geometry node"
    );
    assert_eq!(
        input(&doc, source, rectangle::SIZE.index()),
        Value::Vector(Vector::new(20.0, 12.0))
    );
    assert_eq!(input(&doc, line, stroke::WIDTH.index()), Value::Float(6.0));
    assert_eq!(input(&doc, line, stroke::TAPER.index()), Value::Float(4.0));
    assert_eq!(
        input(&doc, pixels, stroke::WIDTH.index()),
        Value::Float(1.0)
    );
    assert!(same_look(&look(&doc, square), &looks));
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
    // An ellipse stretched takes its radii; a turned polygon its radius and turn.
    let round = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(5.0, 4.0))).unwrap();
    set(
        &mut doc,
        round,
        o::SCALE.index(),
        Value::Vector(Vector::new(3.0, 0.5)),
    );
    ops::apply_transform(&mut doc, round, Apply::Scale).expect("applied");
    let radii = input(&doc, geometry(&doc, round), ellipse::RADII.index());
    assert_eq!(radii, Value::Vector(Vector::new(15.0, 2.0)));
    let three = ops::add_shape(&mut doc, stack, Shape::Triangle(4.0)).unwrap();
    place(&mut doc, three, (50.0, 50.0), 0.5, (2.0, 2.0));
    let looks = look(&doc, three);
    ops::apply_transform(&mut doc, three, Apply::Rotation).expect("applied");
    ops::apply_transform(&mut doc, three, Apply::Scale).expect("applied");
    let source = geometry(&doc, three);
    assert_eq!(
        input(&doc, source, polygon::RADIUS.index()),
        Value::Float(8.0)
    );
    let Value::Float(turn) = input(&doc, source, polygon::ROTATION.index()) else {
        panic!("a turn");
    };
    assert!((turn - 0.5).abs() < 1e-12);
    assert!(same_look(&look(&doc, three), &looks));
}

#[test]
fn what_a_shape_cannot_take_exactly_goes_through_one_transform_node() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    // Stretched under a turn: a rectangle's sides would no longer lie along its axes.
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 6.0))).unwrap();
    place(&mut doc, square, (30.0, 20.0), 0.2, (2.0, 1.0));
    let looks = look(&doc, square);
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, square, Apply::All).expect("applied");
    let moved = geometry(&doc, square);
    assert_eq!(kind_of(&doc, moved), transform_geometry::KIND.id);
    assert_eq!(doc.graph().nodes().count(), nodes + 1);
    assert!(close(world(&doc, square), Affine::IDENTITY, 1e-12));
    assert!(same_look(&look(&doc, square), &looks));
    // Applied again, the node composes what it takes: no second node.
    place(&mut doc, square, (5.0, 0.0), -0.7, (1.5, 3.0));
    let looks = look(&doc, square);
    ops::apply_transform(&mut doc, square, Apply::All).expect("applied");
    assert_eq!(doc.graph().nodes().count(), nodes + 1);
    assert!(same_look(&look(&doc, square), &looks));
    // Still a rectangle by its type.
    assert_eq!(ops::type_of(&doc, square), Some(rectangle::KIND.id));
}

#[test]
fn round_corners_and_inputs_driven_by_links_go_through_a_transform_node() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let shapes = [
        Shape::Rectangle(Vector::new(10.0, 6.0)),
        Shape::Rectangle(Vector::new(10.0, 6.0)),
        Shape::Rectangle(Vector::new(10.0, 6.0)),
        Shape::Ellipse(Vector::new(5.0, 3.0)),
        Shape::Triangle(4.0),
    ];
    let objects = shapes.map(|shape| ops::add_shape(&mut doc, stack, shape).unwrap());
    let sources = objects.map(|object| geometry(&doc, object));
    let [rounded, cornered, sized, round, three] = objects;
    // Round corners under a scale that is not uniform: they would stretch.
    let corner = rectangle::CORNER_RADIUS.index();
    set(&mut doc, sources[0], corner, Value::Float(2.0));
    // A radius a link drives, though the rectangle stores none (#312).
    drive(&mut doc, sources[1], corner, Value::Float(2.0));
    drive(
        &mut doc,
        sources[2],
        rectangle::SIZE.index(),
        Value::Vector(Vector::new(8.0, 8.0)),
    );
    drive(
        &mut doc,
        sources[3],
        ellipse::RADII.index(),
        Value::Vector(Vector::new(4.0, 4.0)),
    );
    drive(
        &mut doc,
        sources[4],
        polygon::RADIUS.index(),
        Value::Float(6.0),
    );
    for object in [rounded, sized, round] {
        place(&mut doc, object, (0.0, 0.0), 0.0, (2.0, 3.0));
    }
    place(&mut doc, cornered, (0.0, 0.0), 0.0, (2.0, 2.0));
    place(&mut doc, three, (0.0, 0.0), 0.4, (2.0, 2.0));
    for object in objects {
        let looks = look(&doc, object);
        ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
        let moved = geometry(&doc, object);
        assert_eq!(kind_of(&doc, moved), transform_geometry::KIND.id);
        assert!(same_look(&look(&doc, object), &looks));
    }
}

#[test]
fn a_geometry_other_objects_share_goes_through_a_node_of_the_object_alone() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let shape = Shape::Rectangle(Vector::new(10.0, 6.0));
    let [a, b] = [(); 2].map(|()| ops::add_shape(&mut doc, stack, shape.clone()).unwrap());
    let source = geometry(&doc, a);
    let into_b = SocketRef::new(b, o::GEOMETRY.index());
    let own = doc.graph().links_into(into_b)[0];
    doc.apply(Edit::Unlink(own)).expect("unlinked");
    let link = doc
        .graph()
        .links_into(SocketRef::new(a, o::GEOMETRY.index()))[0];
    let from = doc.graph().link_of(link).expect("a link").from;
    doc.link(from, into_b).expect("shared");
    place(&mut doc, a, (10.0, 0.0), 0.0, (2.0, 2.0));
    let (looks, theirs) = (look(&doc, a), look(&doc, b));
    ops::apply_transform(&mut doc, a, Apply::Scale).expect("applied");
    assert_eq!(
        kind_of(&doc, geometry(&doc, a)),
        transform_geometry::KIND.id
    );
    assert_eq!(geometry(&doc, b), source);
    assert_eq!(
        input(&doc, source, rectangle::SIZE.index()),
        Value::Vector(Vector::new(10.0, 6.0))
    );
    assert!(same_look(&look(&doc, a), &looks));
    assert!(same_look(&look(&doc, b), &theirs));
}

#[test]
fn a_mirror_stays_in_the_transform_and_strokes_keep_their_sides() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 10.0))).unwrap();
    let line = ops::add_stroke(&mut doc, square).expect("a stroke");
    set(&mut doc, line, stroke::WIDTH.index(), Value::Float(4.0));
    set(
        &mut doc,
        line,
        stroke::ALIGN.index(),
        StrokeAlign::Left.into_value(),
    );
    place(&mut doc, square, (20.0, 10.0), 0.3, (-2.0, 2.0));
    let looks = look(&doc, square);
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, square, Apply::Scale).expect("applied");
    let local = transforms::local(doc.graph(), square).expect("an object");
    assert_eq!(local.scale, Vector::new(-1.0, 1.0));
    // What is left of the scale bakes into the rectangle exactly.
    assert_eq!(doc.graph().nodes().count(), nodes);
    assert_eq!(
        input(&doc, geometry(&doc, square), rectangle::SIZE.index()),
        Value::Vector(Vector::new(20.0, 20.0))
    );
    assert_eq!(input(&doc, line, stroke::WIDTH.index()), Value::Float(8.0));
    assert!(same_look(&look(&doc, square), &looks));
    ops::apply_transform(&mut doc, square, Apply::All).expect("applied");
    let local = transforms::local(doc.graph(), square).expect("an object");
    assert_eq!(
        (local.location, local.rotation, local.scale),
        (Vector::ZERO, 0.0, Vector::new(-1.0, 1.0))
    );
    assert!(same_look(&look(&doc, square), &looks));
    // Mirrored, a polygon takes a turn exactly: the other way.
    let three = ops::add_shape(&mut doc, stack, Shape::Triangle(4.0)).unwrap();
    place(&mut doc, three, (50.0, 50.0), 0.5, (2.0, -2.0));
    let looks = look(&doc, three);
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, three, Apply::Rotation).expect("applied");
    assert_eq!(doc.graph().nodes().count(), nodes);
    assert!(same_look(&look(&doc, three), &looks));
}

#[test]
fn nothing_to_bake_makes_no_step() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 6.0))).unwrap();
    let steps = doc.undo_labels().count();
    for what in [Apply::Location, Apply::Rotation, Apply::Scale, Apply::All] {
        ops::apply_transform(&mut doc, square, what).expect("nothing to apply");
    }
    assert_eq!(doc.undo_labels().count(), steps);
    place(&mut doc, square, (0.0, 0.0), 0.0, (2.0, 2.0));
    let steps = doc.undo_labels().count();
    ops::apply_transform(&mut doc, square, Apply::Scale).expect("applied");
    ops::apply_transform(&mut doc, square, Apply::Scale).expect("nothing left to apply");
    assert_eq!(doc.undo_labels().count(), steps + 1);
}

#[test]
fn a_scale_of_zero_is_left_as_it_was() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let flat = ops::add_shape(&mut doc, stack, Shape::Path(triangle())).unwrap();
    ops::add_stroke(&mut doc, flat).expect("a stroke");
    place(&mut doc, flat, (5.0, 5.0), 0.0, (0.0, 1.0));
    let before = content(&doc);
    for what in [Apply::Scale, Apply::All, Apply::Location] {
        let applied = ops::apply_transform(&mut doc, flat, what);
        assert_eq!(applied, Err(OpError::Degenerate), "{what:?}");
        assert_eq!(content(&doc), before);
    }
    // No point of the world tells where in its own space a new origin would lie.
    let cursor = SetOrigin::ToPoint(Point::new(5.0, 9.0));
    assert_eq!(set_origin(&mut doc, flat, cursor), Err(OpError::Degenerate));
    assert_eq!(content(&doc), before);
    // Its geometry's center does: its origin goes there.
    set_origin(&mut doc, flat, SetOrigin::ToGeometry).expect("set");
    assert!(near(geometry_center(&doc, flat), Point::ORIGIN));
}

#[test]
fn links_driving_a_transform_leave_the_object_as_it_was() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 6.0))).unwrap();
    drive(&mut doc, square, o::ROTATION.index(), Value::Float(0.5));
    let before = content(&doc);
    let applied = ops::apply_transform(&mut doc, square, Apply::Rotation);
    assert_eq!(applied, Err(OpError::Driven));
    let set = set_origin(&mut doc, square, SetOrigin::ToPoint(Point::new(9.0, 9.0)));
    assert_eq!(set, Err(OpError::Driven));
    assert_eq!(content(&doc), before);
}

#[test]
fn strokes_other_objects_share_or_links_drive_are_counted_as_they_stay() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let shape = Shape::Rectangle(Vector::new(10.0, 6.0));
    let [a, b] = [(); 2].map(|()| ops::add_shape(&mut doc, stack, shape.clone()).unwrap());
    let shared = ops::add_stroke(&mut doc, a).expect("a stroke");
    let out = SocketRef::new(shared, stroke::PAINT.index());
    doc.link(out, SocketRef::new(b, o::PAINTS.index()))
        .expect("shared");
    let driven = ops::add_stroke(&mut doc, a).expect("a stroke");
    drive(&mut doc, driven, stroke::WIDTH.index(), Value::Float(2.0));
    let dashed = StrokeSettings {
        dashes: Dashes {
            pattern: vec![4.0, 2.0],
            ..Dashes::default()
        },
        ..StrokeSettings::default()
    };
    doc.apply(Edit::SetSettings {
        node: driven,
        settings: Box::new(Settings::Stroke(Arc::new(dashed))),
    })
    .expect("dashed");
    let settings = ops::stroke_settings(&doc, driven).cloned();
    place(&mut doc, a, (0.0, 0.0), 0.0, (2.0, 2.0));
    let width = input(&doc, shared, stroke::WIDTH.index());
    let unkept = ops::apply_transform(&mut doc, a, Apply::Scale).expect("applied");
    assert_eq!(
        unkept,
        Unkept {
            paints: 2,
            ..Unkept::default()
        }
    );
    assert_eq!(input(&doc, shared, stroke::WIDTH.index()), width);
    assert_eq!(ops::stroke_settings(&doc, driven).cloned(), settings);
}

#[test]
fn instances_follow_a_moved_origin_and_their_source_is_not_applied() {
    let (mut doc, object, _) = triangle_and_child();
    let copies = ops::duplicate_linked(&mut doc, &[object], Vector::new(30.0, 0.0)).unwrap();
    let instance = copies[0].copy;
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let child = ops::add_shape(&mut doc, stack, Shape::Triangle(3.0)).unwrap();
    ops::parent(&mut doc, child, instance).expect("parented");
    let (theirs, child_world) = (look(&doc, instance), world(&doc, child));
    set_origin(&mut doc, object, SetOrigin::ToGeometry).expect("set");
    assert!(same_look(&look(&doc, instance), &theirs));
    assert!(close(world(&doc, child), child_world, 1e-9));
    // Applied, its instances would change: refused, as Blender refuses data others use.
    let before = content(&doc);
    let applied = ops::apply_transform(&mut doc, object, Apply::Scale);
    assert_eq!(applied, Err(OpError::Shared));
    assert_eq!(content(&doc), before);
}

#[test]
fn patterns_follow_their_object_and_their_motif() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let host = ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(40.0, 15.0))).unwrap();
    let motif = ops::add_shape(&mut doc, stack, Shape::Path(triangle())).unwrap();
    let pattern = ops::add_pattern_fill(&mut doc, host, motif).expect("a pattern");
    set(
        &mut doc,
        pattern,
        pattern_fill::ROTATION.index(),
        Value::Float(0.2),
    );
    set(
        &mut doc,
        pattern,
        pattern_fill::SCALE.index(),
        Value::Float(0.5),
    );
    place(&mut doc, host, (100.0, 80.0), 0.4, (2.0, 2.0));
    // Pinned to the object: its lattice takes a move and an even scale exactly, and the region
    // it fills with them.
    let looks = look(&doc, host);
    set_origin(&mut doc, host, SetOrigin::ToPoint(Point::new(90.0, 70.0))).expect("set");
    assert!(same_look(&look(&doc, host), &looks));
    let unkept = ops::apply_transform(&mut doc, host, Apply::Scale).expect("applied");
    assert_eq!(unkept, Unkept::default());
    assert!(same_look(&look(&doc, host), &looks));
    // A turn too, but the bounds of the turned ellipse are not the turned bounds: the region,
    // and the motifs drawn, change (#312).
    let unkept = ops::apply_transform(&mut doc, host, Apply::Rotation).expect("applied");
    assert_eq!(
        unkept,
        Unkept {
            paints: 1,
            ..Unkept::default()
        }
    );
    let turned = look(&doc, host);
    assert!(same_look(
        &Look {
            regions: looks.regions.clone(),
            ..turned
        },
        &looks
    ));
    assert!(!same_look(&look(&doc, host), &looks));
    // Its motif's origin moved: each motif still lies where it did, the lattice moved for it.
    let lattice = |doc: &Document| look(doc, host).lattices[0];
    let first = |lattice: Lattice, center: Point| {
        lattice.origin + lattice.motif.apply_vector(center.to_vector())
    };
    let shown = first(lattice(&doc), geometry_center(&doc, motif));
    set_origin(&mut doc, motif, SetOrigin::ToGeometry).expect("set");
    assert!(near(geometry_center(&doc, motif), Point::ORIGIN));
    assert!(near(first(lattice(&doc), Point::ORIGIN), shown));
    set(
        &mut doc,
        motif,
        o::SCALE.index(),
        Value::Vector(Vector::new(2.0, 2.0)),
    );
    let applied = ops::apply_transform(&mut doc, motif, Apply::Scale);
    assert_eq!(applied, Err(OpError::Shared));
    // Pinned to the document, a lattice needs no change.
    set(
        &mut doc,
        pattern,
        pattern_fill::ANCHOR.index(),
        PatternAnchor::Document.into_value(),
    );
    let phase = input(&doc, pattern, pattern_fill::PHASE.index());
    let unkept = set_origin(&mut doc, host, SetOrigin::ToPoint(Point::ORIGIN)).expect("set");
    assert_eq!(unkept, Unkept::default());
    assert_eq!(input(&doc, pattern, pattern_fill::PHASE.index()), phase);
}

#[test]
fn instanced_fills_pinned_to_the_object_are_counted_as_laid_out_anew() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let host = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(60.0, 40.0))).unwrap();
    let fill = ops::add_instanced_fill(&mut doc, host).expect("an instanced fill");
    let at = Point::new(10.0, 5.0);
    let unkept = set_origin(&mut doc, host, SetOrigin::ToPoint(at)).expect("set");
    assert_eq!(
        unkept,
        Unkept {
            paints: 1,
            ..Unkept::default()
        }
    );
    set(
        &mut doc,
        fill,
        instanced_fill::ANCHOR.index(),
        PatternAnchor::Document.into_value(),
    );
    let unkept = set_origin(&mut doc, host, SetOrigin::ToGeometry).expect("set");
    assert_eq!(unkept, Unkept::default());
}

#[test]
fn a_path_takes_any_transform_into_its_points() {
    let (mut doc, object, child) = triangle_and_child();
    let (looks, child_world) = (look(&doc, object), world(&doc, child));
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert_eq!(doc.graph().nodes().count(), nodes);
    assert!(close(world(&doc, object), Affine::IDENTITY, 1e-12));
    assert!(same_look(&look(&doc, object), &looks));
    assert!(close(world(&doc, child), child_world, 1e-9));
    let path = ops::path_of(&doc, object).expect("still a path");
    let first = path.subpaths[0].anchors[0].position;
    let expected = Affine::translate(Vector::new(100.0, 50.0))
        * Affine::rotate(0.4)
        * Affine::scale(2.0, 1.0)
        * Point::new(10.0, 0.0);
    assert!(near(first, expected));
}
