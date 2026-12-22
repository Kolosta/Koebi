//! Set Origin and Apply: what each moves into what an object holds, the object looking the
//! same, its children kept where they lie, each step undone to the document it changed.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{
    ellipse, group_object as g, path_object as o, polygon, rectangle, stroke, transform_geometry,
};
use koebi_doc::ops::{self, Apply, SetOrigin, Shape};
use koebi_doc::transforms::{self, close};
use koebi_doc::{Collections, Document, Graph, NodeId, SocketRef, SocketValue, StrokeUnits, Value};
use koebi_geom::{Affine, Anchor, Path, Point, Rect, Subpath, Vector};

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
    let (graph, collections) = doc.content();
    (graph.clone(), collections.clone())
}

fn world(doc: &Document, object: NodeId) -> Affine {
    transforms::world(doc.graph(), object)
}

fn origin(doc: &Document, object: NodeId) -> Point {
    world(doc, object) * Point::ORIGIN
}

/// What `object` shows in the world, strokes included.
fn shown(doc: &Document, object: NodeId) -> Rect {
    Evaluator::new()
        .bounds(doc, object)
        .expect("it shows something")
}

fn geometry_center(doc: &Document, object: NodeId) -> Point {
    let bounds = Evaluator::new().geometry_bounds(doc, object);
    bounds.expect("a geometry").center()
}

fn near(a: Point, b: Point) -> bool {
    (a - b).length() < 1e-9
}

fn same_bounds(a: Rect, b: Rect) -> bool {
    near(a.min, b.min) && near(a.max, b.max)
}

/// The node that makes `object`'s geometry.
fn geometry(doc: &Document, object: NodeId) -> NodeId {
    let graph = doc.graph();
    let links = graph.links_into(SocketRef::new(object, o::GEOMETRY.index()));
    graph.link_of(links[0]).expect("a geometry").from.node
}

fn input(doc: &Document, node: NodeId, index: usize) -> Value {
    let node = doc.graph().node(node).expect("a node");
    node.input(index).expect("an input").clone()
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
    let (looks, child_world) = (shown(&doc, object), world(&doc, child));
    let center = world(&doc, object) * Point::new(20.0, 10.0);
    ops::set_origin(&mut doc, object, SetOrigin::ToGeometry).expect("set");
    assert!(near(origin(&doc, object), center));
    assert!(near(geometry_center(&doc, object), Point::ORIGIN));
    assert!(same_bounds(shown(&doc, object), looks));
    assert!(close(world(&doc, child), child_world, 1e-9));
    // Its points moved: Edit mode still edits its path.
    assert!(ops::path_of(&doc, object).is_some());
    assert_eq!(doc.undo_labels().last(), Some("Origin to geometry"));
    // Again, nothing to move: no step.
    let steps = doc.undo_labels().count();
    ops::set_origin(&mut doc, object, SetOrigin::ToGeometry).expect("set");
    assert_eq!(doc.undo_labels().count(), steps);
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn geometry_to_origin_moves_the_object_and_leaves_its_children() {
    let (mut doc, object, child) = triangle_and_child();
    let before = content(&doc);
    let (at, child_world) = (origin(&doc, object), world(&doc, child));
    ops::set_origin(&mut doc, object, SetOrigin::GeometryToOrigin).expect("set");
    assert!(near(origin(&doc, object), at));
    assert!(near(geometry_center(&doc, object), Point::ORIGIN));
    assert!(close(world(&doc, child), child_world, 1e-9));
    assert!(doc.undo());
    assert_eq!(content(&doc), before);
}

#[test]
fn origin_to_a_point_puts_it_there_the_object_staying() {
    let (mut doc, object, child) = triangle_and_child();
    let (looks, child_world) = (shown(&doc, object), world(&doc, child));
    let cursor = Point::new(-30.0, 12.5);
    ops::set_origin(&mut doc, object, SetOrigin::ToPoint(cursor)).expect("set");
    assert!(near(origin(&doc, object), cursor));
    assert!(same_bounds(shown(&doc, object), looks));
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
    let center = shown(&doc, group).center();
    // Elsewhere, then back to the center.
    ops::set_origin(&mut doc, group, SetOrigin::ToPoint(Point::new(0.0, 0.0))).expect("set");
    assert!(near(origin(&doc, group), Point::ORIGIN));
    ops::set_origin(&mut doc, group, SetOrigin::ToGeometry).expect("set");
    assert!(near(origin(&doc, group), center));
    for (member, before) in [a, b].into_iter().zip(members) {
        assert!(close(world(&doc, member), before, 1e-9));
    }
    // Its members brought onto its origin, wherever it lies.
    let away = Point::new(200.0, 100.0);
    ops::set_origin(&mut doc, group, SetOrigin::ToPoint(away)).expect("set");
    ops::set_origin(&mut doc, group, SetOrigin::GeometryToOrigin).expect("set");
    assert!(near(origin(&doc, group), away));
    assert!(near(shown(&doc, group).center(), away));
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
    let (looks, nodes) = (shown(&doc, square), doc.graph().nodes().count());
    ops::apply_transform(&mut doc, square, Apply::Scale).expect("applied");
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
    assert!(same_bounds(shown(&doc, square), looks));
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
    let looks = shown(&doc, three);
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
    assert!(same_bounds(shown(&doc, three), looks));
}

#[test]
fn what_a_shape_cannot_take_exactly_goes_through_one_transform_node() {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    // Mirrored, then moved: a rectangle's contour would start elsewhere.
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 6.0))).unwrap();
    place(&mut doc, square, (30.0, 20.0), 0.2, (-2.0, 1.0));
    let looks = shown(&doc, square);
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, square, Apply::Scale).expect("applied");
    let moved = geometry(&doc, square);
    let graph = doc.graph();
    assert_eq!(
        graph.node(moved).unwrap().kind().id(),
        transform_geometry::KIND.id
    );
    assert_eq!(graph.nodes().count(), nodes + 1);
    // Applied again, the node composes what it takes: no second node.
    ops::apply_transform(&mut doc, square, Apply::All).expect("applied");
    assert_eq!(doc.graph().nodes().count(), nodes + 1);
    assert!(close(world(&doc, square), Affine::IDENTITY, 1e-12));
    assert!(same_bounds(shown(&doc, square), looks));
    // Still a rectangle by its type.
    assert_eq!(ops::type_of(&doc, square), Some(rectangle::KIND.id));
}

#[test]
fn a_path_takes_any_transform_into_its_points() {
    let (mut doc, object, child) = triangle_and_child();
    let (looks, child_world) = (shown(&doc, object), world(&doc, child));
    let nodes = doc.graph().nodes().count();
    ops::apply_transform(&mut doc, object, Apply::All).expect("applied");
    assert_eq!(doc.graph().nodes().count(), nodes);
    assert!(close(world(&doc, object), Affine::IDENTITY, 1e-12));
    assert!(same_bounds(shown(&doc, object), looks));
    assert!(close(world(&doc, child), child_world, 1e-9));
    let path = ops::path_of(&doc, object).expect("still a path");
    let first = path.subpaths[0].anchors[0].position;
    let expected = Affine::translate(Vector::new(100.0, 50.0))
        * Affine::rotate(0.4)
        * Affine::scale(2.0, 1.0)
        * Point::new(10.0, 0.0);
    assert!(near(first, expected));
}
