//! What object inputs read as their objects change, whatever those draw: a hidden group's
//! members and a hidden instance's source, an instance's source placed by the instance; and
//! a group placed by what its member gives closes a cycle, the link or the reference refused.

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{group_object, object_info, path_data, path_object};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::transforms;
use koebi_doc::{Document, Edit, Invalid, LinkStatus, NodeId, ObjectSpace, SocketRef, Value};
use koebi_geom::{Path, Point, Rect, Vector};

use super::{close, geometry_bounds, info_of, rectangle, refer, source};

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
