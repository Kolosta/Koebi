//! Object inputs (ADR 0042): Object Info and Path Data giving what the object they refer to
//! gives, evaluated again when it changes; references refused where they would close a cycle,
//! emptied with their object and brought back by undo, followed by copies; the editors' static
//! reader reading them as evaluation does; node groups taking objects through their interface.

use koebi_doc::eval::{Evaluator, Inspected, Inspection};
use koebi_doc::kinds::{object_info, path_data, path_object, rectangle};
use koebi_doc::ops::{self, OpError, Reach, Shape};
use koebi_doc::{
    Document, Edit, LinkStatus, NodeId, ObjectSpace, SocketEnum, SocketRef, Value, transforms,
};
use koebi_geom::{Affine, Rect, Transform, Vector};

mod converting;
mod cycles;
mod edits;
mod groups;
mod measures;
mod reads;
mod regions;

/// A page with a 10 by 4 rectangle moved to (30, 20) and turned a quarter: the document, its
/// page's stack and the rectangle.
fn rectangle() -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(10.0, 4.0));
    let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
    let local = Transform {
        location: Vector::new(30.0, 20.0),
        rotation: core::f64::consts::FRAC_PI_2,
        scale: Vector::new(1.0, 1.0),
    };
    ops::set_transform(&mut doc, object, local).expect("placed");
    (doc, page.stack, object)
}

/// An Object Info node referring to `object`, in `space`.
fn info_of(doc: &mut Document, object: NodeId, space: ObjectSpace) -> NodeId {
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    refer(doc, info, object_info::OBJECT.index(), Some(object)).expect("referred");
    set_space(doc, info, space);
    info
}

fn set_space(doc: &mut Document, info: NodeId, space: ObjectSpace) {
    let value = Value::Enum(ObjectSpace::KIND, space.index());
    doc.apply(Edit::SetInput {
        node: info,
        index: object_info::SPACE.index(),
        value,
    })
    .expect("a space");
}

fn refer(
    doc: &mut Document,
    node: NodeId,
    index: usize,
    object: Option<NodeId>,
) -> Result<(), OpError> {
    ops::refer(doc, &[], node, index, object)
}

/// The node linked into input `index` of `node`.
fn source(doc: &Document, node: NodeId, index: usize) -> NodeId {
    let graph = doc.graph();
    let link = graph.links_into(SocketRef::new(node, index))[0];
    graph.link_of(link).expect("a link").from.node
}

/// What output `output` of `node` gives, in the document's graph.
fn output(evaluator: &mut Evaluator, doc: &Document, node: NodeId, output: usize) -> Inspection {
    let gray = koebi_core::LinearRgba::new(0.5, 0.5, 0.5, 1.0);
    (evaluator.previewer(doc)).inspect(&[], node, Inspected::Output(output), gray)
}

fn transform_of(evaluator: &mut Evaluator, doc: &Document, info: NodeId) -> Affine {
    match output(evaluator, doc, info, object_info::TRANSFORM.index()) {
        Inspection::Value(Value::Transform(transform)) => Some(transform),
        _ => None,
    }
    .expect("object info gives a transform")
}

/// A path object's geometry, in its own space: what feeds it, as it draws it.
fn geometry_bounds(evaluator: &mut Evaluator, doc: &Document, object: NodeId) -> Rect {
    evaluator
        .geometry_bounds(doc, object)
        .expect("some geometry")
}

fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 1e-9 && (a.max - b.max).length() < 1e-9
}

#[test]
fn object_info_gives_the_transform_of_the_object_it_refers_to_in_either_space() {
    let (mut doc, _, object) = rectangle();
    // In a group moved by (100, 0): its world lies further than its placement.
    let group = ops::group(&mut doc, &[object]).expect("a group");
    ops::set_location(&mut doc, group, Vector::new(100.0, 0.0)).expect("moved");
    let local = info_of(&mut doc, object, ObjectSpace::Local);
    let world = info_of(&mut doc, object, ObjectSpace::World);
    let mut evaluator = Evaluator::new();
    let placement = transforms::parent_inverse(doc.graph(), object)
        * transforms::local(doc.graph(), object)
            .expect("placed")
            .to_affine();
    assert!(transforms::close(
        transform_of(&mut evaluator, &doc, local),
        placement,
        1e-9
    ));
    let placed = transforms::world(doc.graph(), object);
    assert!(transforms::close(
        transform_of(&mut evaluator, &doc, world),
        placed,
        1e-9
    ));
    assert!(
        (placed.translation() - placement.translation() - Vector::new(100.0, 0.0)).length() < 1e-9
    );
    // Its parts: location, rotation, scale.
    let read = |evaluator: &mut Evaluator, index: usize| match output(evaluator, &doc, world, index)
    {
        Inspection::Value(value) => value,
        other => panic!("a value, not {other:?}"),
    };
    let Value::Vector(location) = read(&mut evaluator, object_info::LOCATION.index()) else {
        panic!("a location");
    };
    assert!((location - placed.translation()).length() < 1e-9);
    let Value::Float(rotation) = read(&mut evaluator, object_info::ROTATION.index()) else {
        panic!("a rotation");
    };
    assert!((rotation - core::f64::consts::FRAC_PI_2).abs() < 1e-9);
    let Value::Vector(scale) = read(&mut evaluator, object_info::SCALE.index()) else {
        panic!("a scale");
    };
    assert!((scale - Vector::new(1.0, 1.0)).length() < 1e-9);
    // Inspected, its object input shows the object.
    let gray = koebi_core::LinearRgba::new(0.5, 0.5, 0.5, 1.0);
    let shown = (evaluator.previewer(&doc)).inspect(
        &[],
        world,
        Inspected::Input(object_info::OBJECT.index()),
        gray,
    );
    assert_eq!(shown, Inspection::Value(Value::Object(Some(object))));
}

#[test]
fn without_an_object_object_info_gives_the_identity_and_nothing_drawn() {
    let (mut doc, _, _) = rectangle();
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    let mut evaluator = Evaluator::new();
    assert_eq!(transform_of(&mut evaluator, &doc, info), Affine::IDENTITY);
    let scale = output(&mut evaluator, &doc, info, object_info::SCALE.index());
    assert_eq!(
        scale,
        Inspection::Value(Value::Vector(Vector::new(1.0, 1.0)))
    );
    for index in [object_info::GEOMETRY.index(), object_info::LAYER.index()] {
        assert_eq!(
            output(&mut evaluator, &doc, info, index),
            Inspection::Nothing
        );
    }
}

#[test]
fn object_info_and_path_data_give_the_path_of_the_object_they_refer_to() {
    let (mut doc, stack, object) = rectangle();
    let shown =
        ops::add_shape(&mut doc, stack, Shape::Path(koebi_geom::Path::default())).expect("a path");
    let data = source(&doc, shown, path_object::GEOMETRY.index());
    let mut evaluator = Evaluator::new();
    let own = geometry_bounds(&mut evaluator, &doc, object);
    // Path Data gives it in the object's own space: a 10 by 4 rectangle about the origin.
    refer(&mut doc, data, path_data::OBJECT.index(), Some(object)).expect("referred");
    assert!(close(geometry_bounds(&mut evaluator, &doc, shown), own));
    // Object Info gives it in either space: turned and moved in the world's.
    let info = info_of(&mut doc, object, ObjectSpace::World);
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::GEOMETRY.index()),
        SocketRef::new(shown, path_object::GEOMETRY.index()),
        0,
    )
    .expect("linked");
    let placed = Rect::new(
        koebi_geom::Point::new(28.0, 15.0),
        koebi_geom::Point::new(32.0, 25.0),
    );
    assert!(close(geometry_bounds(&mut evaluator, &doc, shown), placed));
    set_space(&mut doc, info, ObjectSpace::Local);
    assert!(close(geometry_bounds(&mut evaluator, &doc, shown), own));
    // A group gives its members' paths together, in its space or the world's.
    let other =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("another");
    let group = ops::group(&mut doc, &[object, other]).expect("a group");
    refer(&mut doc, info, object_info::OBJECT.index(), Some(group)).expect("referred");
    set_space(&mut doc, info, ObjectSpace::World);
    let both = placed.union(Rect::new(
        koebi_geom::Point::new(-1.0, -1.0),
        koebi_geom::Point::new(1.0, 1.0),
    ));
    assert!(close(geometry_bounds(&mut evaluator, &doc, shown), both));
    // What a fresh evaluator draws, the kept one draws.
    assert_eq!(evaluator.programs(&doc), Evaluator::new().programs(&doc));
}

#[test]
fn what_the_object_gives_changing_evaluates_again_what_refers_to_it() {
    let (mut doc, stack, object) = rectangle();
    let shown =
        ops::add_shape(&mut doc, stack, Shape::Path(koebi_geom::Path::default())).expect("a path");
    let data = source(&doc, shown, path_object::GEOMETRY.index());
    refer(&mut doc, data, path_data::OBJECT.index(), Some(object)).expect("referred");
    let info = info_of(&mut doc, object, ObjectSpace::World);
    let mut evaluator = Evaluator::new();
    evaluator.programs(&doc);
    transform_of(&mut evaluator, &doc, info);
    // Its size: the path that stands in for the other's.
    let size = source(&doc, object, path_object::GEOMETRY.index());
    doc.apply(Edit::SetInput {
        node: size,
        index: rectangle::SIZE.index(),
        value: Value::Vector(Vector::new(6.0, 6.0)),
    })
    .expect("resized");
    evaluator.reset_stats();
    let bounds = geometry_bounds(&mut evaluator, &doc, shown);
    assert!((bounds.max.x - 3.0).abs() < 1e-9, "{bounds:?}");
    assert_eq!(evaluator.stats.of(path_data::KIND.id), 1);
    // Its place: what Object Info gives of it.
    ops::set_location(&mut doc, object, Vector::new(-5.0, 0.0)).expect("moved");
    assert!(
        (transform_of(&mut evaluator, &doc, info).translation() - Vector::new(-5.0, 0.0)).length()
            < 1e-9
    );
    // Nothing of it: nothing of them.
    let unrelated =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).expect("another");
    evaluator.programs(&doc);
    ops::set_location(&mut doc, unrelated, Vector::new(9.0, 9.0)).expect("moved");
    evaluator.reset_stats();
    evaluator.programs(&doc);
    assert_eq!(evaluator.stats.of(path_data::KIND.id), 0);
    assert_eq!(evaluator.stats.of(object_info::KIND.id), 0);
}

#[test]
fn a_reference_that_would_close_a_cycle_or_names_no_object_is_refused() {
    let (mut doc, _, object) = rectangle();
    let size = source(&doc, object, path_object::GEOMETRY.index());
    // An Object Info driving the object's size cannot refer to it.
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::SCALE.index()),
        SocketRef::new(size, rectangle::SIZE.index()),
        0,
    )
    .expect("linked");
    let before = doc.graph().clone();
    let steps = doc.undo_labels().count();
    let input = object_info::OBJECT.index();
    assert_eq!(
        refer(&mut doc, info, input, Some(object)),
        Err(OpError::Cycle)
    );
    assert!(!ops::may_refer(
        doc.graph(),
        SocketRef::new(info, input),
        object
    ));
    // Nor to what is no object, nor to itself.
    assert_eq!(
        refer(&mut doc, info, input, Some(size)),
        Err(OpError::WrongKind(size))
    );
    assert_eq!(
        refer(&mut doc, info, input, Some(info)),
        Err(OpError::WrongKind(info))
    );
    // An input that holds no object takes none.
    assert_eq!(
        refer(&mut doc, size, rectangle::SIZE.index(), Some(object)),
        Err(OpError::WrongKind(size))
    );
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), steps);
    // The field lists the others: not the object it drives.
    let stack = transforms::stack_of(doc.graph(), object).expect("a stack");
    let another =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).expect("another");
    let listed = ops::referable(&doc, SocketRef::new(info, input));
    assert!(listed.contains(&another));
    assert!(!listed.contains(&object));
    assert!(!listed.contains(&size) && !listed.contains(&info));
}

#[test]
fn a_reference_closing_a_cycle_through_another_reference_is_refused() {
    let (mut doc, stack, first) = rectangle();
    let second =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("another");
    // The first's place sizes the second; the second's sizes the first.
    let sizes = |doc: &mut Document, of: NodeId, to: NodeId| {
        let info = info_of(doc, of, ObjectSpace::World);
        let size = source(doc, to, path_object::GEOMETRY.index());
        ops::link_into(
            doc,
            &[],
            SocketRef::new(info, object_info::SCALE.index()),
            SocketRef::new(size, rectangle::SIZE.index()),
            0,
        )
        .expect("linked");
        info
    };
    sizes(&mut doc, first, second);
    let info = doc.add_node(object_info::KIND).expect("an Object Info");
    let size = source(&doc, first, path_object::GEOMETRY.index());
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::SCALE.index()),
        SocketRef::new(size, rectangle::SIZE.index()),
        0,
    )
    .expect("linked");
    let input = object_info::OBJECT.index();
    assert_eq!(
        refer(&mut doc, info, input, Some(second)),
        Err(OpError::Cycle)
    );
    assert!(!ops::referable(&doc, SocketRef::new(info, input)).contains(&second));
}

#[test]
fn a_link_closing_a_cycle_through_a_reference_is_invalid() {
    let (mut doc, _, object) = rectangle();
    let size = source(&doc, object, path_object::GEOMETRY.index());
    let info = info_of(&mut doc, object, ObjectSpace::World);
    let link = ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::SCALE.index()),
        SocketRef::new(size, rectangle::SIZE.index()),
        0,
    )
    .expect("linked");
    assert_eq!(
        doc.graph().status(link),
        Some(LinkStatus::Invalid(koebi_doc::Invalid::Cycle))
    );
    // Emptied, the reference lets the link be.
    refer(&mut doc, info, object_info::OBJECT.index(), None).expect("emptied");
    assert!(matches!(
        doc.graph().status(link),
        Some(LinkStatus::Valid(_))
    ));
    // Nothing goes round: the evaluator still draws the object.
    refer(&mut doc, info, object_info::OBJECT.index(), Some(object)).expect_err("a cycle now");
    let mut evaluator = Evaluator::new();
    assert!(evaluator.bounds(&doc, object).is_some());
}

#[test]
fn removing_an_object_empties_the_references_to_it_and_undo_brings_them_back() {
    let (mut doc, stack, object) = rectangle();
    let shown =
        ops::add_shape(&mut doc, stack, Shape::Path(koebi_geom::Path::default())).expect("a path");
    let data = source(&doc, shown, path_object::GEOMETRY.index());
    refer(&mut doc, data, path_data::OBJECT.index(), Some(object)).expect("referred");
    let info = info_of(&mut doc, object, ObjectSpace::World);
    let referred = |doc: &Document| {
        [
            SocketRef::new(data, path_data::OBJECT.index()),
            SocketRef::new(info, object_info::OBJECT.index()),
        ]
        .map(|input| doc.graph().reference(input))
    };
    assert_eq!(referred(&doc), [Some(object); 2]);
    let before = doc.graph().clone();
    for removal in [Reach::Alone, Reach::WithInputs] {
        ops::remove_nodes(&mut doc, &[], &[object], removal).expect("removed");
        assert_eq!(referred(&doc), [None; 2], "{removal:?}");
        assert_eq!(doc.graph().referrers(object).count(), 0);
        let node = doc.graph().node(info).expect("Object Info stays");
        assert_eq!(
            node.input(object_info::OBJECT.index()),
            Some(&Value::Object(None))
        );
        assert!(doc.undo());
        assert_eq!(referred(&doc), [Some(object); 2], "{removal:?}");
        assert_eq!(*doc.graph(), before);
    }
    // Deleted as the Viewport deletes it, redone and undone.
    ops::delete(&mut doc, object).expect("deleted");
    assert_eq!(referred(&doc), [None; 2]);
    assert!(doc.undo());
    assert!(doc.redo());
    assert_eq!(referred(&doc), [None; 2]);
    assert!(doc.undo());
    assert_eq!(referred(&doc), [Some(object); 2]);
}

#[test]
fn an_object_cannot_go_into_the_stack_of_a_group_it_feeds_through_a_reference() {
    let (mut doc, stack, object) = rectangle();
    let other =
        ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(2.0, 2.0))).expect("another");
    let group = ops::group(&mut doc, &[object]).expect("a group");
    // The other's path is the group's.
    let info = info_of(&mut doc, group, ObjectSpace::World);
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::GEOMETRY.index()),
        SocketRef::new(other, path_object::GEOMETRY.index()),
        0,
    )
    .expect("linked");
    let feeding = ops::feeding(&doc, &[other]);
    assert!(feeding.contains(&group), "{feeding:?}");
    assert!(feeding.contains(&info));
}

#[test]
fn copies_refer_to_the_copies_of_the_objects_they_refer_to() {
    let (mut doc, stack, object) = rectangle();
    let shown =
        ops::add_shape(&mut doc, stack, Shape::Path(koebi_geom::Path::default())).expect("a path");
    let data = source(&doc, shown, path_object::GEOMETRY.index());
    refer(&mut doc, data, path_data::OBJECT.index(), Some(object)).expect("referred");
    let referred_by_copy = |doc: &Document, copy: NodeId| {
        let data = source(doc, copy, path_object::GEOMETRY.index());
        doc.graph()
            .reference(SocketRef::new(data, path_data::OBJECT.index()))
    };
    // Copied alone, it refers to the object still.
    let copies = ops::duplicate(&mut doc, &[shown], Vector::ZERO).expect("copied");
    assert_eq!(referred_by_copy(&doc, copies[0].copy), Some(object));
    // Copied with it, to its copy.
    let copies = ops::duplicate(&mut doc, &[object, shown], Vector::ZERO).expect("copied");
    let copy_of = |original: NodeId| {
        copies
            .iter()
            .find(|copy| copy.of == original)
            .expect("a copy")
            .copy
    };
    assert_eq!(
        referred_by_copy(&doc, copy_of(shown)),
        Some(copy_of(object))
    );
    // Pasted in another document without it, to nothing.
    let mut kept = ops::copy_objects(&doc, &[shown])
        .expect("copied")
        .expect("something");
    let (mut elsewhere, page) = ops::new_document().expect("a document");
    let pasted = ops::paste_objects(&mut elsewhere, &mut kept, page.page).expect("pasted");
    let pasted = pasted.first().expect("a copy").copy;
    assert_eq!(referred_by_copy(&elsewhere, pasted), None);
    let data = source(&elsewhere, pasted, path_object::GEOMETRY.index());
    let node = elsewhere.graph().node(data).expect("its path");
    assert_eq!(
        node.input(path_data::OBJECT.index()),
        Some(&Value::Object(None))
    );
}

#[test]
fn the_static_reader_reads_object_info_as_evaluation_does() {
    let (mut doc, stack, object) = rectangle();
    let follower = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0)))
        .expect("a follower");
    let info = info_of(&mut doc, object, ObjectSpace::World);
    for (output, input) in [
        (object_info::LOCATION.index(), path_object::LOCATION.index()),
        (object_info::ROTATION.index(), path_object::ROTATION.index()),
    ] {
        ops::link_into(
            &mut doc,
            &[],
            SocketRef::new(info, output),
            SocketRef::new(follower, input),
            0,
        )
        .expect("linked");
    }
    let mut evaluator = Evaluator::new();
    let evaluated = match output(&mut evaluator, &doc, follower, path_object::WORLD.index()) {
        Inspection::Value(Value::Transform(world)) => world,
        other => panic!("a transform, not {other:?}"),
    };
    let read = transforms::world(doc.graph(), follower);
    assert!(
        transforms::close(read, evaluated, 1e-9),
        "{read:?} {evaluated:?}"
    );
    assert!(transforms::close(
        read,
        transforms::world(doc.graph(), object),
        1e-9
    ));
}
