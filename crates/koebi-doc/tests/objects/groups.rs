//! Node groups and object inputs: a group takes an object through its interface, its graph
//! holding no reference; grouping a node holding one gives it to the use, and ungrouping gives
//! it back; a reference that would run through the use refuses the grouping.

use koebi_doc::eval::{Evaluator, Inspected, Inspection};
use koebi_doc::kinds::{object_info, transform_geometry};
use koebi_doc::ops::{self, OpError};
use koebi_doc::{
    Document, Edit, GroupSocket, Interface, KindRef, NodeId, ObjectSpace, Quantity, SocketEnum,
    SocketRef, SocketType, Value, transforms,
};
use koebi_geom::Affine;

use super::{info_of, output, rectangle, refer, transform_of};

#[test]
fn a_node_group_takes_an_object_through_its_interface_and_holds_no_reference() {
    let (mut doc, _, object) = rectangle();
    let interface = Interface {
        inputs: vec![GroupSocket {
            name: "Object".into(),
            ty: SocketType::Object,
            quantity: Quantity::Scalar,
        }],
        outputs: vec![GroupSocket {
            name: "Transform".into(),
            ty: SocketType::Transform,
            quantity: Quantity::Scalar,
        }],
    };
    let group = doc.add_group("Where", interface).expect("a group");
    let graph = &doc.graph().group(group).expect("the group").graph;
    let end = |is_input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .expect("an end")
    };
    let (input, output_end) = (end(true), end(false));
    let inner = doc
        .add_node_in(&[group], KindRef::Static(object_info::KIND))
        .expect("an Object Info");
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(inner, object_info::OBJECT.index()),
    )
    .expect("a link");
    doc.link_in(
        &[group],
        SocketRef::new(inner, object_info::TRANSFORM.index()),
        SocketRef::new(output_end, 0),
    )
    .expect("a link");
    set_space_in(&mut doc, group, inner);
    let user = doc.use_group(group).expect("a use");
    refer(&mut doc, user, 0, Some(object)).expect("referred");
    let mut evaluator = Evaluator::new();
    let given = match output(&mut evaluator, &doc, user, 0) {
        Inspection::Value(Value::Transform(transform)) => transform,
        other => panic!("a transform, not {other:?}"),
    };
    let world = transforms::world(doc.graph(), object);
    assert!(transforms::close(given, world, 1e-9));
    // The static reader reads it through the group too.
    let read = transforms::input_value(doc.graph(), SocketRef::new(user, 0));
    assert_eq!(read, Some(Value::Object(Some(object))));
    // Inside, a node holds no reference.
    let held = doc
        .add_node_in(&[group], KindRef::Static(object_info::KIND))
        .expect("another");
    assert!(matches!(
        ops::refer(
            &mut doc,
            &[group],
            held,
            object_info::OBJECT.index(),
            Some(object)
        ),
        Err(OpError::Customized(_))
    ));
    assert!(ops::refer(&mut doc, &[group], held, object_info::OBJECT.index(), None).is_ok());
    // A held one, as a file could put there, refers to nothing.
    doc.apply(Edit::within(
        &[group],
        Edit::SetInput {
            node: held,
            index: object_info::OBJECT.index(),
            value: Value::Object(Some(object)),
        },
    ))
    .expect("held");
    let scoped = (evaluator.previewer(&doc)).inspect(
        &[user],
        held,
        Inspected::Output(object_info::TRANSFORM.index()),
        koebi_core::LinearRgba::new(0.5, 0.5, 0.5, 1.0),
    );
    assert_eq!(
        scoped,
        Inspection::Value(Value::Transform(Affine::IDENTITY))
    );
}

fn set_space_in(doc: &mut Document, group: koebi_doc::GroupId, info: NodeId) {
    let value = Value::Enum(ObjectSpace::KIND, ObjectSpace::World.index());
    doc.apply(Edit::within(
        &[group],
        Edit::SetInput {
            node: info,
            index: object_info::SPACE.index(),
            value,
        },
    ))
    .expect("a space");
}

#[test]
fn grouping_a_node_holding_a_reference_gives_the_reference_to_the_use() {
    let (mut doc, _, object) = rectangle();
    let info = info_of(&mut doc, object, ObjectSpace::World);
    // What it gives goes out of the group, into a Transform Geometry.
    let moved = doc
        .add_node(transform_geometry::KIND)
        .expect("a Transform Geometry");
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(info, object_info::TRANSFORM.index()),
        SocketRef::new(moved, transform_geometry::TRANSFORM.index()),
        0,
    )
    .expect("linked");
    let mut evaluator = Evaluator::new();
    let before = transform_of(&mut evaluator, &doc, info);
    let user = ops::group_nodes(&mut doc, &[], &[info], "Where").expect("grouped");
    let graph = doc.graph();
    let KindRef::Group { group, interface } = graph.node(user).expect("the use").kind() else {
        panic!("a use");
    };
    assert_eq!(interface.inputs.len(), 1);
    assert_eq!(interface.inputs[0].ty, SocketType::Object);
    assert_eq!(graph.reference(SocketRef::new(user, 0)), Some(object));
    // Inside, the copy holds none: the group's input brings the object.
    let inner = &graph.group(*group).expect("the group").graph;
    let copy = (inner.nodes())
        .find(|node| node.kind().id() == object_info::KIND.id)
        .expect("the copy");
    assert_eq!(
        copy.input(object_info::OBJECT.index()),
        Some(&Value::Object(None))
    );
    assert_eq!(
        inner
            .links_into(SocketRef::new(copy.id(), object_info::OBJECT.index()))
            .len(),
        1
    );
    let transform = interface
        .outputs
        .iter()
        .position(|socket| socket.ty == SocketType::Transform)
        .expect("the transform goes out");
    let given = match output(&mut evaluator, &doc, user, transform) {
        Inspection::Value(Value::Transform(given)) => given,
        other => panic!("a transform, not {other:?}"),
    };
    assert!(transforms::close(given, before, 1e-9));
    // Ungrouped, the node refers to it again.
    let back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    let again = (back.iter().copied())
        .find(|&node| doc.graph().node(node).map(|n| n.kind().id()) == Some(object_info::KIND.id))
        .expect("Object Info back");
    let input = SocketRef::new(again, object_info::OBJECT.index());
    assert_eq!(doc.graph().reference(input), Some(object));
}

/// A node group of interface `inputs` and `outputs` (name and type), its Group Input and Group
/// Output.
fn group_of(
    doc: &mut Document,
    inputs: &[(&str, SocketType)],
    outputs: &[(&str, SocketType)],
) -> (koebi_doc::GroupId, NodeId, NodeId) {
    let socket = |&(name, ty): &(&str, SocketType)| GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: inputs.iter().map(socket).collect(),
        outputs: outputs.iter().map(socket).collect(),
    };
    let group = doc.add_group("Group", interface).expect("a group");
    let graph = &doc.graph().group(group).expect("the group").graph;
    let end = |is_input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .expect("an end")
    };
    (group, end(true), end(false))
}

#[test]
fn a_use_passes_the_same_object_on_while_nothing_of_it_changes() {
    let (mut doc, _, object) = rectangle();
    let inputs = [
        ("Object", SocketType::Object),
        ("Amount", SocketType::Float),
    ];
    let (group, input, output_end) =
        group_of(&mut doc, &inputs, &[("Transform", SocketType::Transform)]);
    let inner = doc
        .add_node_in(&[group], KindRef::Static(object_info::KIND))
        .expect("an Object Info");
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(inner, object_info::OBJECT.index()),
    )
    .expect("a link");
    doc.link_in(
        &[group],
        SocketRef::new(inner, object_info::TRANSFORM.index()),
        SocketRef::new(output_end, 0),
    )
    .expect("a link");
    let user = doc.use_group(group).expect("a use");
    refer(&mut doc, user, 0, Some(object)).expect("referred");
    let mut evaluator = Evaluator::new();
    output(&mut evaluator, &doc, user, 0);
    // Another input of the use changes: what reads the object inside stays.
    doc.apply(Edit::SetInput {
        node: user,
        index: 1,
        value: Value::Float(2.0),
    })
    .expect("set");
    evaluator.reset_stats();
    output(&mut evaluator, &doc, user, 0);
    assert_eq!(evaluator.stats.of(object_info::KIND.id), 0);
    // The object moves: it evaluates again.
    ops::set_location(&mut doc, object, koebi_geom::Vector::new(-5.0, 0.0)).expect("moved");
    evaluator.reset_stats();
    let given = match output(&mut evaluator, &doc, user, 0) {
        Inspection::Value(Value::Transform(transform)) => transform,
        other => panic!("a transform, not {other:?}"),
    };
    assert_eq!(evaluator.stats.of(object_info::KIND.id), 1);
    let world = transforms::world(doc.graph(), object);
    assert!(transforms::close(given, world, 1e-9));
}

#[test]
fn a_path_whose_points_a_group_gives_from_an_object_is_not_edited_as_its_own() {
    let (mut doc, stack, object) = rectangle();
    let object_socket = [("Object", SocketType::Object)];
    let (group, input, output_end) = group_of(&mut doc, &object_socket, &object_socket);
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(output_end, 0),
    )
    .expect("a link");
    let user = doc.use_group(group).expect("a use");
    refer(&mut doc, user, 0, Some(object)).expect("referred");
    let shown = ops::add_shape(
        &mut doc,
        stack,
        ops::Shape::Path(koebi_geom::Path::default()),
    )
    .expect("a path");
    assert!(ops::path_of(&doc, shown).is_some());
    let data = super::source(&doc, shown, koebi_doc::kinds::path_object::GEOMETRY.index());
    assert_eq!(ops::path_data_of(&doc, shown), Some(data));
    // An object of another geometry has no path node.
    assert_eq!(ops::path_data_of(&doc, object), None);
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(user, 0),
        SocketRef::new(data, koebi_doc::kinds::path_data::OBJECT.index()),
        0,
    )
    .expect("linked");
    // Its points are the object's, edited there; its path node is still the one making it.
    assert!(ops::path_of(&doc, shown).is_none());
    assert_eq!(ops::path_data_of(&doc, shown), Some(data));
    let mut evaluator = Evaluator::new();
    let own = super::geometry_bounds(&mut evaluator, &doc, object);
    assert!(super::close(
        super::geometry_bounds(&mut evaluator, &doc, shown),
        own
    ));
}

#[test]
fn grouping_refuses_a_reference_that_would_run_through_the_use() {
    let (mut doc, _, object) = rectangle();
    // A vector placing the object, and an Object Info reading it: grouped, the use would place
    // what it refers to.
    let value = doc
        .add_node(koebi_doc::kinds::vector::KIND)
        .expect("a vector");
    let location = koebi_doc::kinds::path_object::LOCATION.index();
    ops::link_into(
        &mut doc,
        &[],
        SocketRef::new(value, 0),
        SocketRef::new(object, location),
        0,
    )
    .expect("linked");
    let info = info_of(&mut doc, object, ObjectSpace::World);
    let before = doc.graph().clone();
    assert_eq!(
        ops::group_nodes(&mut doc, &[], &[value, info], "Loop"),
        Err(OpError::Inexact)
    );
    assert_eq!(*doc.graph(), before);
}

#[test]
fn grouping_leaves_no_reference_inside_and_refuses_one_beside_a_link_not_valid() {
    let (mut doc, stack, object) = rectangle();
    let other = ops::add_shape(
        &mut doc,
        stack,
        ops::Shape::Rectangle(koebi_geom::Vector::new(2.0, 2.0)),
    )
    .expect("another");
    let input = object_info::OBJECT.index();
    // A reference a valid link hides: the copy inside holds none.
    let object_socket = [("Object", SocketType::Object)];
    let (group, start, end) = group_of(&mut doc, &object_socket, &object_socket);
    doc.link_in(&[group], SocketRef::new(start, 0), SocketRef::new(end, 0))
        .expect("a link");
    let passing = doc.use_group(group).expect("a use");
    refer(&mut doc, passing, 0, Some(object)).expect("referred");
    let hidden = info_of(&mut doc, other, ObjectSpace::World);
    doc.link_in(
        &[],
        SocketRef::new(passing, 0),
        SocketRef::new(hidden, input),
    )
    .expect("linked");
    let user = ops::group_nodes(&mut doc, &[], &[hidden], "Hidden").expect("grouped");
    let graph = doc.graph();
    let Some(KindRef::Group { group, .. }) = graph.node(user).map(koebi_doc::Node::kind) else {
        panic!("a use");
    };
    let inner = &graph.group(*group).expect("the group").graph;
    assert!(inner.nodes().all(|node| {
        (0..node.kind().input_count())
            .all(|index| !matches!(node.input(index), Some(Value::Object(Some(_)))))
    }));
    // Beside a link that is not valid, it is read: grouping would replace the link, from a
    // node grouped with it as from one outside.
    let size = doc
        .add_node(koebi_doc::kinds::float::KIND)
        .expect("a number");
    let read = info_of(&mut doc, other, ObjectSpace::World);
    doc.link_in(&[], SocketRef::new(size, 0), SocketRef::new(read, input))
        .expect("linked");
    let before = doc.graph().clone();
    assert_eq!(
        ops::group_nodes(&mut doc, &[], &[size, read], "Beside"),
        Err(OpError::Inexact)
    );
    assert_eq!(*doc.graph(), before);
}
