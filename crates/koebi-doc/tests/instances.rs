//! Instances copying their source's placement: linked from the source's location, rotation and
//! scale as they resolve, one step to set, left where they lie once no longer copied, and kept
//! by copies and Make Single.

use koebi_doc::eval::Evaluator;
use koebi_doc::file::{self, DocumentFile};
use koebi_doc::kinds::{instance_object as i, path_object as o, vector};
use koebi_doc::ops::{self, Copies, OpError, Shape};
use koebi_doc::transforms::{self, Locks};
use koebi_doc::{Document, Edit, NodeId, SocketRef, Value};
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
fn copying_replaces_what_drove_the_part_until_undone() {
    let (mut doc, square, instance) = source_and_instance();
    let value = doc.add_node(vector::KIND).expect("a vector");
    let location = SocketRef::new(instance, i::LOCATION.index());
    let drivers = |doc: &Document| -> Vec<SocketRef> {
        (doc.graph().links_into(location).iter())
            .filter_map(|&id| doc.graph().link_of(id))
            .map(|link| link.from)
            .collect()
    };
    doc.link(SocketRef::new(value, 0), location)
        .expect("linked");
    assert!(!ops::copies(&doc, instance).location);
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    let passed = o::KIND.pass_through_of(o::LOCATION.index()).unwrap();
    assert_eq!(drivers(&doc), [SocketRef::new(square, passed)]);
    assert!(doc.undo());
    assert_eq!(drivers(&doc), [SocketRef::new(value, 0)]);
}

#[test]
fn each_part_no_longer_copied_keeps_the_value_it_took() {
    let (mut doc, square, instance) = source_and_instance();
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    let moved = Transform {
        location: Vector::new(-3.0, 9.0),
        rotation: 1.25,
        scale: Vector::new(0.5, 4.0),
    };
    ops::set_transform(&mut doc, square, moved).expect("moved");
    for (copies, part) in [
        (
            Copies {
                rotation: false,
                ..ALL
            },
            "rotation",
        ),
        (
            Copies {
                location: true,
                ..Copies::default()
            },
            "scale",
        ),
        (Copies::default(), "location"),
    ] {
        ops::set_copies(&mut doc, instance, copies).expect("set");
        assert_eq!(ops::copies(&doc, instance), copies, "{part}");
        assert_eq!(local(&doc, instance), moved, "{part}");
    }
    assert_eq!(transforms::driven(doc.graph(), instance), Locks::default());
    // The square moves alone now.
    ops::set_transform(&mut doc, square, Transform::IDENTITY).expect("moved");
    assert_eq!(local(&doc, instance), moved);
}

#[test]
fn only_an_instance_showing_an_object_copies() {
    let (mut doc, square, instance) = source_and_instance();
    assert_eq!(ops::copies(&doc, square), Copies::default());
    assert!(matches!(
        ops::set_copies(&mut doc, square, ALL),
        Err(OpError::WrongKind(_))
    ));
    // An instance whose source is gone shows nothing, and copies nothing.
    let source = SocketRef::new(instance, i::SOURCE.index());
    for id in doc.graph().links_into(source).to_vec() {
        doc.apply(Edit::Unlink(id)).expect("unlinked");
    }
    assert_eq!(ops::copies(&doc, instance), Copies::default());
    assert!(matches!(
        ops::set_copies(&mut doc, instance, ALL),
        Err(OpError::Customized(_))
    ));
}

#[test]
fn a_copy_closing_a_loop_is_refused_and_one_kept_invalid_is_left_as_it_is() {
    let (mut doc, square, instance) = source_and_instance();
    // The square's location is the instance's, then the instance shows the square again:
    // copying the square's location would close a loop.
    let source = SocketRef::new(instance, i::SOURCE.index());
    let shown = (doc.graph().links_into(source).iter())
        .find_map(|&id| doc.graph().link_of(id))
        .expect("its source")
        .from;
    for id in doc.graph().links_into(source).to_vec() {
        doc.apply(Edit::Unlink(id)).expect("unlinked");
    }
    let passed = i::KIND.pass_through_of(i::LOCATION.index()).unwrap();
    doc.link(
        SocketRef::new(instance, passed),
        SocketRef::new(square, o::LOCATION.index()),
    )
    .expect("linked");
    doc.link(shown, source).expect("shown again");
    let links = |doc: &Document| doc.graph().links().copied().collect::<Vec<_>>();
    let (before, steps) = (links(&doc), doc.undo_labels().count());
    let refused = ops::set_copies(&mut doc, instance, ALL);
    assert!(
        matches!(refused, Err(OpError::Customized(_))),
        "{refused:?}"
    );
    assert_eq!((links(&doc), doc.undo_labels().count()), (before, steps));
    // A copy link drawn anyway stays invalid, copying nothing; asking for it again changes
    // nothing, nor does asking for no copy.
    let location = o::KIND.pass_through_of(o::LOCATION.index()).unwrap();
    doc.link(
        SocketRef::new(square, location),
        SocketRef::new(instance, i::LOCATION.index()),
    )
    .expect("linked anyway");
    let (before, steps) = (links(&doc), doc.undo_labels().count());
    let again = Copies {
        location: true,
        ..Copies::default()
    };
    assert!(ops::set_copies(&mut doc, instance, again).is_err());
    ops::set_copies(&mut doc, instance, Copies::default()).expect("nothing to change");
    assert_eq!((links(&doc), doc.undo_labels().count()), (before, steps));
    assert_eq!(ops::copies(&doc, instance), Copies::default());
    assert_eq!(transforms::driven(doc.graph(), instance), Locks::default());
}

#[test]
fn copies_keep_what_an_instance_copies_and_make_single_the_values_it_took() {
    let (mut doc, square, instance) = source_and_instance();
    let copies = Copies {
        rotation: false,
        ..ALL
    };
    ops::set_copies(&mut doc, instance, copies).expect("copied");
    // A copy of the instance shows the same source and copies the same of it, in this document
    // or pasted.
    let copy = ops::duplicate(&mut doc, &[instance], SHIFT).expect("a copy")[0].copy;
    assert_eq!(ops::copies(&doc, copy), copies);
    let page = ops::pages(&doc).next().expect("a page");
    let mut copied = ops::copy_objects(&doc, &[instance])
        .expect("copied")
        .expect("something to copy");
    let pasted = ops::paste_objects(&mut doc, &mut copied, page).expect("pasted")[0].copy;
    assert_eq!(ops::copies(&doc, pasted), copies);
    // Made single, it keeps the values it took, and the square moves alone.
    ops::set_location(&mut doc, square, Vector::new(5.0, 5.0)).expect("moved");
    let before = local(&doc, instance);
    ops::make_single(&mut doc, instance).expect("made single");
    assert_eq!(local(&doc, instance), before);
    assert_eq!(transforms::driven(doc.graph(), instance), Locks::default());
    ops::set_location(&mut doc, square, Vector::new(50.0, 0.0)).expect("moved");
    assert_eq!(local(&doc, instance), before);
    assert_drawn_at_its_world(&doc, instance, instance);
}

#[test]
fn an_instance_pasted_in_another_document_brings_its_source_and_copies_it() {
    let (mut doc, _, instance) = source_and_instance();
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    let mut copied = ops::copy_objects(&doc, &[instance])
        .expect("copied")
        .expect("something to copy");
    let mut other = Document::new();
    let page = ops::add_page(&mut other).expect("a page").page;
    let pasted = ops::paste_objects(&mut other, &mut copied, page).expect("pasted");
    let instance = (pasted.iter())
        .map(|pair| pair.copy)
        .find(|&copy| ops::source_of(&other, copy).is_some())
        .expect("the instance pasted");
    assert_eq!(ops::copies(&other, instance), ALL);
}

#[test]
fn what_an_instance_copies_survives_a_save() {
    let (mut doc, _, instance) = source_and_instance();
    ops::set_copies(&mut doc, instance, ALL).expect("copied");
    let file = DocumentFile {
        document: doc,
        ..DocumentFile::default()
    };
    let (back, issues) = file::read(&file::write(&file)).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    assert_eq!(ops::copies(&back.document, instance), ALL);
    assert_eq!(back.document.content(), file.document.content());
}

/// Regression: an object taking an instance's rotation, which the instance copies of its
/// source, follows the source's turns in an evaluation that keeps its caches.
#[test]
fn what_takes_a_copied_rotation_follows_it_through_the_caches() {
    let Scene {
        mut doc,
        stack,
        square,
        instance,
    } = scene();
    let rotation = Copies {
        rotation: true,
        ..Copies::default()
    };
    ops::set_copies(&mut doc, instance, rotation).expect("copied");
    let follower =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 2.0))).expect("a square");
    let passed = i::KIND.pass_through_of(i::ROTATION.index()).unwrap();
    doc.link(
        SocketRef::new(instance, passed),
        SocketRef::new(follower, o::ROTATION.index()),
    )
    .expect("linked");
    let mut evaluator = Evaluator::new();
    let before = evaluator.bounds(&doc, follower).expect("drawn");
    let mut turned = local(&doc, square);
    turned.rotation += 0.75;
    ops::set_transform(&mut doc, square, turned).expect("turned");
    assert_eq!(local(&doc, follower).rotation, turned.rotation);
    // Drawn turned, as an evaluation from scratch draws it.
    let after = evaluator.bounds(&doc, follower).expect("drawn");
    let fresh = Evaluator::new().bounds(&doc, follower).expect("drawn");
    assert_ne!(before, fresh);
    assert_eq!(after, fresh);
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

#[test]
fn an_instance_shows_another_source_copying_what_it_copied_in_one_step() {
    let Scene {
        mut doc,
        stack,
        square,
        instance,
    } = scene();
    let circle =
        ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(5.0, 5.0))).expect("a circle");
    let there = Transform {
        location: Vector::new(-20.0, 15.0),
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, circle, there).expect("placed");
    let location = Copies {
        location: true,
        ..Copies::default()
    };
    ops::set_copies(&mut doc, instance, location).expect("copies its location");
    let steps = doc.undo_labels().count();
    ops::set_source(&mut doc, instance, circle).expect("shows the circle");
    assert_eq!(ops::source_of(&doc, instance), Some(circle));
    // It still copies the location, now the circle's.
    assert_eq!(ops::copies(&doc, instance), location);
    assert_eq!(local(&doc, instance).location, there.location);
    assert_drawn_at_its_world(&doc, instance, circle);
    assert_eq!(doc.undo_labels().count(), steps + 1, "one step");
    assert_eq!(doc.undo_labels().last(), Some("Set Source"));
    // The same source again changes nothing.
    ops::set_source(&mut doc, instance, circle).expect("nothing to do");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    doc.undo();
    assert_eq!(ops::source_of(&doc, instance), Some(square));
    assert_eq!(ops::copies(&doc, instance), location);
    assert_eq!(local(&doc, instance).location, local(&doc, square).location);
}

#[test]
fn a_source_drawing_from_the_instance_is_refused() {
    let Scene {
        mut doc,
        stack,
        square,
        instance,
    } = scene();
    let masked =
        ops::add_shape(&mut doc, stack, Shape::Ellipse(Vector::new(5.0, 5.0))).expect("a circle");
    // The circle draws through the instance's coverage: it draws from the instance.
    ops::use_as_mask(&mut doc, &[instance], masked).expect("masks the circle");
    assert_eq!(ops::sources(&doc, instance), [square]);
    let steps = doc.undo_labels().count();
    assert_eq!(
        ops::set_source(&mut doc, instance, masked),
        Err(OpError::Cycle)
    );
    assert_eq!(ops::source_of(&doc, instance), Some(square));
    assert_eq!(doc.undo_labels().count(), steps, "nothing changed");
    // Only a path object shows in an instance: neither itself nor another instance.
    assert_eq!(
        ops::set_source(&mut doc, instance, instance),
        Err(OpError::WrongKind(instance))
    );
}

#[test]
fn a_source_whose_copied_part_comes_from_the_instance_is_refused() {
    let Scene {
        mut doc,
        stack,
        square,
        instance,
    } = scene();
    let follower =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).expect("a square");
    // The follower takes the instance's location: copying the follower's would loop.
    let location = i::KIND.pass_through_of(i::LOCATION.index()).unwrap();
    doc.link(
        SocketRef::new(instance, location),
        SocketRef::new(follower, o::LOCATION.index()),
    )
    .expect("linked");
    // Copying nothing, the instance may show it.
    assert_eq!(ops::sources(&doc, instance), [square, follower]);
    let copied = Copies {
        location: true,
        ..Copies::default()
    };
    ops::set_copies(&mut doc, instance, copied).expect("copies its location");
    assert_eq!(ops::sources(&doc, instance), [square]);
    let steps = doc.undo_labels().count();
    assert_eq!(
        ops::set_source(&mut doc, instance, follower),
        Err(OpError::Cycle)
    );
    assert_eq!(ops::source_of(&doc, instance), Some(square));
    assert_eq!(ops::copies(&doc, instance), copied);
    assert_eq!(doc.undo_labels().count(), steps, "nothing changed");
    // Its rotation copied instead, the follower may stand.
    let rotation = Copies {
        rotation: true,
        ..Copies::default()
    };
    ops::set_copies(&mut doc, instance, rotation).expect("copies its rotation");
    assert_eq!(ops::sources(&doc, instance), [square, follower]);
    ops::set_source(&mut doc, instance, follower).expect("shows the follower");
    assert_eq!(ops::copies(&doc, instance), rotation);
}
