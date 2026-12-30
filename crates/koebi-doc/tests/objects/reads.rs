//! What object inputs read as their objects change, whatever those draw: a hidden group's
//! members and a hidden instance's source, an instance's source placed by the instance; and
//! a group placed by what its member gives closes a cycle, the link or the reference refused.

use koebi_doc::eval::{Evaluator, Inspection};
use koebi_doc::kinds::{group_object, merge, object_info, path_data, path_object};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::transforms;
use koebi_doc::{Document, Edit, Invalid, LinkStatus, NodeId, ObjectSpace, SocketRef, Value};
use koebi_geom::{Path, Point, Rect, Transform, Vector};

use super::{close, geometry_bounds, info_of, output, rectangle, refer, source};

/// Gives the rectangle of path object `object` the size `size`.
fn resize(doc: &mut Document, object: NodeId, size: Vector) {
    let shape = source(doc, object, path_object::GEOMETRY.index());
    doc.apply(Edit::SetInput {
        node: shape,
        index: rectangle::SIZE.index(),
        value: Value::Vector(size),
    })
    .expect("resized");
}

/// A path object of no points of its own in `stack`, and its Path Data.
fn empty_path(doc: &mut Document, stack: NodeId) -> (NodeId, NodeId) {
    let shown = ops::add_shape(doc, stack, Shape::Path(Path::default())).expect("a path");
    (shown, source(doc, shown, path_object::GEOMETRY.index()))
}

#[test]
fn a_hidden_group_gives_its_members_paths_as_they_change() {
    let (mut doc, stack, object) = rectangle();
    let (shown, data) = empty_path(&mut doc, stack);
    let group = ops::group(&mut doc, &[object]).expect("a group");
    ops::set_visible(&mut doc, group, false).expect("hidden");
    refer(&mut doc, data, path_data::OBJECT.index(), Some(group)).expect("referred");
    let mut evaluator = Evaluator::new();
    evaluator.programs(&doc);
    let before = geometry_bounds(&mut evaluator, &doc, shown);
    resize(&mut doc, object, Vector::new(6.0, 6.0));
    let after = geometry_bounds(&mut evaluator, &doc, shown);
    assert!(!close(before, after), "{before:?}");
    assert!(close(
        after,
        geometry_bounds(&mut Evaluator::new(), &doc, shown)
    ));
    assert_eq!(evaluator.programs(&doc), Evaluator::new().programs(&doc));
}

#[test]
fn an_instance_of_a_group_gives_its_members_paths_each_time_it_is_shown() {
    let (mut doc, stack, object) = rectangle();
    let group = ops::group(&mut doc, &[object]).expect("a group");
    let linked = |doc: &mut Document, x: f64| {
        ops::duplicate_linked(doc, &[group], Vector::new(x, 0.0)).expect("an instance")[0].copy
    };
    let twice = [linked(&mut doc, 100.0), linked(&mut doc, 200.0)];
    let both = ops::group(&mut doc, &twice).expect("a group of instances");
    let shown_again =
        ops::duplicate_linked(&mut doc, &[both], Vector::new(0.0, 500.0)).expect("an instance");
    // The path object draws, in the world, the paths Object Info gives of `object`.
    let placed = |doc: &mut Document, object: NodeId| {
        let info = info_of(doc, object, ObjectSpace::World);
        let (shown, _) = empty_path(doc, stack);
        let geometry = SocketRef::new(info, object_info::GEOMETRY.index());
        let into = SocketRef::new(shown, path_object::GEOMETRY.index());
        ops::link_into(doc, &[], geometry, into, 0).expect("linked");
        shown
    };
    let member = placed(&mut doc, object);
    let one = placed(&mut doc, twice[0]);
    let two = placed(&mut doc, both);
    let again = placed(&mut doc, shown_again[0].copy);
    let moved = |bounds: Rect, x: f64, y: f64| {
        Rect::new(
            bounds.min + Vector::new(x, y),
            bounds.max + Vector::new(x, y),
        )
    };
    let mut evaluator = Evaluator::new();
    let own = geometry_bounds(&mut evaluator, &doc, member);
    let spread = |bounds: Rect| moved(bounds, 100.0, 0.0).union(moved(bounds, 200.0, 0.0));
    assert!(close(
        geometry_bounds(&mut evaluator, &doc, one),
        moved(own, 100.0, 0.0)
    ));
    // The group shown twice counts twice, and so through an instance of what holds both.
    assert!(close(
        geometry_bounds(&mut evaluator, &doc, two),
        spread(own)
    ));
    let further = moved(spread(own), 0.0, 500.0);
    assert!(close(geometry_bounds(&mut evaluator, &doc, again), further));
    // What becomes of the member reaches them all, the group hidden or not.
    ops::set_visible(&mut doc, group, false).expect("hidden");
    evaluator.programs(&doc);
    resize(&mut doc, object, Vector::new(6.0, 6.0));
    for shown in [one, two, again] {
        let after = geometry_bounds(&mut evaluator, &doc, shown);
        assert!(close(
            after,
            geometry_bounds(&mut Evaluator::new(), &doc, shown)
        ));
        assert!((after.height() - 6.0).abs() < 1e-9, "{after:?}");
    }
    // A group in no space shows nothing through its instances.
    let flat = Transform {
        scale: Vector::new(0.0, 1.0),
        ..Transform::IDENTITY
    };
    ops::set_transform(&mut doc, group, flat).expect("flattened");
    assert_eq!(evaluator.geometry_bounds(&doc, again), None);
}

#[test]
fn an_instance_gives_its_sources_path_placed_by_it_hidden_or_not() {
    let (mut doc, stack, object) = rectangle();
    let shift = Vector::new(50.0, 0.0);
    let instance = ops::duplicate_linked(&mut doc, &[object], shift).expect("an instance")[0].copy;
    let (local, data) = empty_path(&mut doc, stack);
    refer(&mut doc, data, path_data::OBJECT.index(), Some(instance)).expect("referred");
    // In the world, through Object Info: the source's path where the instance places it.
    let info = info_of(&mut doc, instance, ObjectSpace::World);
    let (placed, _) = empty_path(&mut doc, stack);
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::GEOMETRY.index()),
        SocketRef::new(placed, path_object::GEOMETRY.index()),
        0,
    )
    .expect("linked");
    let mut evaluator = Evaluator::new();
    let own = geometry_bounds(&mut evaluator, &doc, object);
    assert!(close(geometry_bounds(&mut evaluator, &doc, local), own));
    let world = transforms::world(doc.graph(), instance);
    let corners = [
        own.min,
        Point::new(own.max.x, own.min.y),
        own.max,
        Point::new(own.min.x, own.max.y),
    ]
    .map(|corner| world * corner);
    let expected = Rect::new(corners[0], corners[0]);
    let expected = corners[1..].iter().fold(expected, |bounds, &corner| {
        bounds.union(Rect::new(corner, corner))
    });
    assert!(close(
        geometry_bounds(&mut evaluator, &doc, placed),
        expected
    ));
    // Hidden, it still gives its source's path, as that changes.
    ops::set_visible(&mut doc, instance, false).expect("hidden");
    evaluator.programs(&doc);
    resize(&mut doc, object, Vector::new(6.0, 6.0));
    let after = geometry_bounds(&mut evaluator, &doc, local);
    assert!(!close(after, own), "{after:?}");
    assert!(close(
        after,
        geometry_bounds(&mut Evaluator::new(), &doc, local)
    ));
    assert_eq!(evaluator.programs(&doc), Evaluator::new().programs(&doc));
}

/// A group of the rectangle of [`rectangle`]: the document, the group and its member.
fn grouped() -> (Document, NodeId, NodeId) {
    let (mut doc, _, object) = rectangle();
    let group = ops::group(&mut doc, &[object]).expect("a group");
    (doc, group, object)
}

#[test]
fn a_group_placed_by_what_its_member_gives_closes_a_cycle() {
    // Its location, where Object Info says its member lies: the member lies in the group's
    // space, which no link shows. The link closes a cycle, and reading where they lie ends.
    let (mut doc, group, object) = grouped();
    let info = info_of(&mut doc, object, ObjectSpace::World);
    let location = group_object::LOCATION.index();
    let link = doc
        .link_in(
            &[],
            SocketRef::new(info, object_info::LOCATION.index()),
            SocketRef::new(group, location),
        )
        .expect("linked");
    assert_eq!(
        doc.graph().status(link),
        Some(LinkStatus::Invalid(Invalid::Cycle))
    );
    let placed = transforms::world(doc.graph(), object);
    transforms::input_value(doc.graph(), SocketRef::new(group, location));
    let mut evaluator = Evaluator::new();
    assert_eq!(evaluator.programs(&doc), Evaluator::new().programs(&doc));
    let info_transform = super::transform_of(&mut evaluator, &doc, info);
    assert!(transforms::close(info_transform, placed, 1e-9));
    // The link first: the reference is refused, and so is one to the group it places.
    let (mut doc, group, object) = grouped();
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::LOCATION.index()),
        SocketRef::new(group, location),
        0,
    )
    .expect("linked");
    for referred in [object, group] {
        assert_eq!(
            refer(&mut doc, info, object_info::OBJECT.index(), Some(referred)),
            Err(OpError::Cycle)
        );
    }
}

#[test]
fn an_object_whose_layer_moves_to_another_stack_by_its_link_lies_there() {
    // Its link dragged from its group's Merge to its page's touches neither its node nor its
    // group's: it lies in the page's space all the same.
    let (mut doc, stack, object) = rectangle();
    let group = ops::group(&mut doc, &[object]).expect("a group");
    ops::set_location(&mut doc, group, Vector::new(100.0, 0.0)).expect("moved");
    let mut evaluator = Evaluator::new();
    let world = path_object::WORLD.index();
    let mut agree = |doc: &Document| {
        let read = transforms::world(doc.graph(), object);
        let drawn = output(&mut evaluator, doc, object, world);
        assert_eq!(drawn, Inspection::Value(Value::Transform(read)));
        read
    };
    let before = agree(&doc);
    let layer = SocketRef::new(object, path_object::LAYER.index());
    let link = (doc.graph().links_from(layer).next())
        .expect("in its stack")
        .id;
    let to = SocketRef::new(stack, merge::LAYERS.index());
    assert_eq!(ops::move_link(&mut doc, &[], link, to, 0), Ok(true));
    assert_ne!(agree(&doc), before);
    assert!(doc.undo());
    assert_eq!(agree(&doc), before);
}
