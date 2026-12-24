//! Instances copying their source's placement: linked from the source's location, rotation and
//! scale as they resolve, one step to set, left where they lie once no longer copied, and kept
//! by copies and Make Single.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{instance_object as i, path_object as o, vector};
use koebi_doc::ops::{self, Copies, OpError, Shape};
use koebi_doc::{Document, NodeId, SocketRef, Value, transforms};
use koebi_geom::{Transform, Vector};

const SHIFT: Vector = Vector::new(30.0, -4.0);

/// Every part copied.
const ALL: Copies = Copies {
    location: true,
    rotation: true,
    scale: true,
};

/// A document of a square on a page, turned and stretched, and a linked duplicate of it.
struct Scene {
    doc: Document,
    /// The page's stack.
    stack: NodeId,
    square: NodeId,
    instance: NodeId,
}

fn scene() -> Scene {
    let mut doc = Document::new();
    let stack = ops::add_page(&mut doc).expect("a page").stack;
    let square = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(10.0, 10.0)))
        .expect("a square");
    let placed = Transform {
        location: Vector::new(60.0, 40.0),
        rotation: 0.5,
        scale: Vector::new(2.0, 1.0),
    };
    ops::set_transform(&mut doc, square, placed).expect("placed");
    let instance =
        ops::duplicate_linked(&mut doc, &[square], SHIFT).expect("a linked copy")[0].copy;
    Scene {
        doc,
        stack,
        square,
        instance,
    }
}

/// [`scene`] without its stack.
fn source_and_instance() -> (Document, NodeId, NodeId) {
    let Scene {
        doc,
        square,
        instance,
        ..
    } = scene();
    (doc, square, instance)
}

fn local(doc: &Document, object: NodeId) -> Transform {
    transforms::local(doc.graph(), object).expect("an object")
}

/// Asserts that evaluation draws `object` where [`transforms::world`] places it, the geometry
/// of `shape` (its own, or its source's for an instance).
fn assert_drawn_at_its_world(doc: &Document, object: NodeId, shape: NodeId) {
    let mut evaluator = Evaluator::new();
    let drawn = evaluator.bounds(doc, object).expect("drawn").center();
    let own = evaluator.geometry_bounds(doc, shape).expect("a geometry");
    let placed = transforms::world(doc.graph(), object) * own.center();
    assert!(
        (drawn - placed).length() < 1e-9,
        "{object:?} is drawn at {drawn:?}, placed at {placed:?}"
    );
}

#[test]
fn an_instance_copies_its_source_s_placement_as_it_resolves_in_one_step() {
    let (mut doc, square, instance) = source_and_instance();
    assert_eq!(ops::copies(&doc, instance), Copies::default());
    let steps = doc.undo_labels().count();
    let copies = Copies {
        scale: false,
        ..ALL
    };
    ops::set_copies(&mut doc, instance, copies).expect("copied");
    assert_eq!(ops::copies(&doc, instance), copies);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    // Its location and rotation are the square's, its scale its own: they hold as the square
    // moves, turns and stretches.
    let moved = Transform {
        location: Vector::new(10.0, 20.0),
        rotation: -0.25,
        scale: Vector::new(3.0, 3.0),
    };
    ops::set_transform(&mut doc, square, moved).expect("moved");
    let placed = local(&doc, instance);
    assert_eq!(placed.location, moved.location);
    assert_eq!(placed.rotation, moved.rotation);
    assert_eq!(placed.scale, Vector::new(2.0, 1.0));
    // What a link drives, the editors hold.
    let driven = transforms::driven(doc.graph(), instance);
    assert!(driven.location && driven.rotation && !driven.scale);
    assert_drawn_at_its_world(&doc, instance, square);
    // One step undoes both links.
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(ops::copies(&doc, instance), Copies::default());
}

#[test]
fn an_instance_no_longer_copying_stays_where_it_lies() {
    let (mut doc, square, instance) = source_and_instance();
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    ops::set_location(&mut doc, square, Vector::new(100.0, 50.0)).expect("moved");
    ops::set_copies(&mut doc, instance, Copies::default()).expect("no longer copied");
    assert_eq!(ops::copies(&doc, instance), Copies::default());
    assert_eq!(local(&doc, instance).location, Vector::new(100.0, 50.0));
    // The square moves alone now.
    ops::set_location(&mut doc, square, Vector::new(0.0, 0.0)).expect("moved");
    assert_eq!(local(&doc, instance).location, Vector::new(100.0, 50.0));
    assert_drawn_at_its_world(&doc, instance, square);
}

#[test]
fn a_copied_part_takes_what_drives_the_source_s() {
    let (mut doc, square, instance) = source_and_instance();
    let value = doc.add_node(vector::KIND).expect("a vector");
    let at = Vector::new(-20.0, 15.0);
    ops::set_property(&mut doc, value, vector::VALUE.index(), Value::Vector(at)).expect("set");
    doc.link(
        SocketRef::new(value, 0),
        SocketRef::new(square, o::LOCATION.index()),
    )
    .expect("linked");
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    assert_eq!(local(&doc, instance).location, at);
    assert_drawn_at_its_world(&doc, instance, square);
}

#[test]
fn copying_replaces_what_drove_the_part() {
    let (mut doc, _, instance) = source_and_instance();
    let value = doc.add_node(vector::KIND).expect("a vector");
    let location = SocketRef::new(instance, i::LOCATION.index());
    doc.link(SocketRef::new(value, 0), location)
        .expect("linked");
    assert!(!ops::copies(&doc, instance).location);
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    let from: Vec<_> = (doc.graph().links_into(location).iter())
        .filter_map(|&id| doc.graph().link_of(id))
        .map(|link| link.from.node)
        .collect();
    assert_eq!(from.len(), 1);
    assert_ne!(from[0], value);
}

#[test]
fn only_an_instance_of_an_object_copies() {
    let (mut doc, square, _) = source_and_instance();
    assert_eq!(ops::copies(&doc, square), Copies::default());
    assert!(matches!(
        ops::set_copies(&mut doc, square, ALL),
        Err(OpError::WrongKind(_))
    ));
}

#[test]
fn copies_and_make_single_keep_what_an_instance_copies() {
    let (mut doc, square, instance) = source_and_instance();
    let copies = Copies {
        rotation: false,
        ..ALL
    };
    ops::set_copies(&mut doc, instance, copies).expect("copied");
    // A copy of the instance shows the same source and copies the same of it.
    let copy = ops::duplicate(&mut doc, &[instance], SHIFT).expect("a copy")[0].copy;
    assert_eq!(ops::copies(&doc, copy), copies);
    // Made single, it still takes the square's location and scale.
    ops::make_single(&mut doc, instance).expect("made single");
    ops::set_location(&mut doc, square, Vector::new(5.0, 5.0)).expect("moved");
    assert_eq!(local(&doc, instance).location, Vector::new(5.0, 5.0));
    assert!(transforms::driven(doc.graph(), instance).scale);
    assert_drawn_at_its_world(&doc, instance, instance);
}

#[test]
fn what_takes_an_object_s_placement_takes_its_linked_copy_s_or_its_single_copy_s() {
    let Scene {
        mut doc,
        stack,
        square,
        instance,
    } = scene();
    // A second square whose location is the first's.
    let follower =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).expect("a square");
    let passed = |kind: &koebi_doc::NodeKind, input: usize| kind.pass_through_of(input).unwrap();
    doc.link(
        SocketRef::new(square, passed(o::KIND, o::LOCATION.index())),
        SocketRef::new(follower, o::LOCATION.index()),
    )
    .expect("linked");
    let pair = ops::duplicate_linked(&mut doc, &[square, follower], SHIFT).expect("copies");
    let (square2, follower2) = (pair[0].copy, pair[1].copy);
    // The follower's linked copy takes the square's linked copy's location, its instance's.
    let into = SocketRef::new(follower2, i::LOCATION.index());
    let from = (doc.graph().links_into(into).iter())
        .find_map(|&id| doc.graph().link_of(id))
        .expect("a link")
        .from;
    let location = passed(i::KIND, i::LOCATION.index());
    assert_eq!(from, SocketRef::new(square2, location));
    assert_eq!(
        local(&doc, follower2).location,
        local(&doc, square2).location
    );
    // A square taking the instance's location takes the same of it once single.
    let other =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).expect("a square");
    doc.link(
        SocketRef::new(instance, location),
        SocketRef::new(other, o::LOCATION.index()),
    )
    .expect("linked");
    ops::make_single(&mut doc, instance).expect("made single");
    ops::set_location(&mut doc, instance, Vector::new(-7.0, 3.0)).expect("moved");
    assert_eq!(local(&doc, other).location, Vector::new(-7.0, 3.0));
}
