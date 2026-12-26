//! What crosses an interface when nodes are ungrouped (`ops::ungroup_nodes`, ADR 0036): a link
//! converting on one side only becomes a direct link of its status, a value the use or its
//! Group Output holds goes on the inputs it fed as they read it, and what an input could not
//! read exactly is refused, changing nothing.

mod common;

use std::sync::Arc;

use common::grouping::{
    assert_refused, end, entering, group_of, link, programs, set_input, square, state,
};
use koebi_core::LinearRgba;
use koebi_doc::kinds::{fill, float, path_object, preview, transform_geometry};
use koebi_doc::ops::{self, OpError};
use koebi_doc::{
    Conversion, Edit, Geometry, GroupSocket, Interface, Invalid, KindRef, LinkStatus, Quantity,
    SocketRef, SocketType, Value,
};
use koebi_geom::{Path, Point, Rect};

const GREEN: LinearRgba = LinearRgba::new(0.0, 1.0, 0.0, 1.0);

/// `edit`, inside group `id`.
fn in_group(id: koebi_doc::GroupId, edit: Edit) -> Edit {
    Edit::InGroup {
        id,
        edit: Box::new(edit),
    }
}

#[test]
fn a_link_converting_into_a_use_links_directly_when_nothing_converts_inside() {
    let (mut doc, _, _, fill, _, _) = square();
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    // A number enters the color the group takes, as a gray.
    let level = doc.add_node(float::KIND).expect("a float");
    set_input(&mut doc, level, 0, Value::Float(0.25));
    link(&mut doc, (level, 0), (user, 0));
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    // No value node: the fill alone, linked from the number.
    let [copy] = put_back[..] else {
        panic!("the fill alone: {put_back:?}");
    };
    assert_eq!(
        entering(&doc, (copy, fill::COLOR.index())),
        Some((
            SocketRef::new(level, 0),
            LinkStatus::Valid(Conversion::Gray)
        ))
    );
}

#[test]
fn a_link_converting_into_group_output_links_directly_when_nothing_converts_outside() {
    let (mut doc, _, _, fill, _, source) = square();
    let user = ops::group_nodes(&mut doc, &[], &[source], "Source").expect("grouped");
    // Inside, a number gives the group's color, as a gray.
    let id = group_of(&doc, user);
    let level = (doc.add_node_in(&[id], KindRef::Static(float::KIND))).expect("a float");
    let value = Value::Float(0.3);
    let edit = Edit::SetInput {
        node: level,
        index: 0,
        value,
    };
    doc.apply(in_group(id, edit)).expect("set");
    let output = SocketRef::new(end(&doc, id, false), 0);
    (doc.link_in(&[id], SocketRef::new(level, 0), output)).expect("linked inside");
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    // No value node: the Color node and the number, put back.
    assert_eq!(put_back.len(), 2);
    let (from, status) = entering(&doc, (fill, fill::COLOR.index())).expect("a link");
    assert_eq!(status, LinkStatus::Valid(Conversion::Gray));
    assert!(put_back.contains(&from.node));
    assert_eq!(
        doc.graph().node(from.node).expect("a node").kind().id(),
        float::KIND.id
    );
}

#[test]
fn an_invalid_link_into_group_output_leaves_its_value_on_the_inputs_the_use_fed() {
    let (mut doc, _, _, fill, _, source) = square();
    let user = ops::group_nodes(&mut doc, &[], &[source], "Source").expect("grouped");
    // Inside, a paint cannot be the group's color: Group Output takes its own.
    let id = group_of(&doc, user);
    let painting = (doc.add_node_in(&[id], KindRef::Static(fill::KIND))).expect("a fill");
    let output = end(&doc, id, false);
    let into = SocketRef::new(output, 0);
    (doc.link_in(&[id], SocketRef::new(painting, 0), into)).expect("linked inside");
    let edit = Edit::SetInput {
        node: output,
        index: 0,
        value: Value::Color(GREEN),
    };
    doc.apply(in_group(id, edit)).expect("set");
    let drawn = programs(&doc);
    ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    let types = Invalid::Types {
        from: SocketType::Paint,
        to: SocketType::Color,
    };
    let (from, status) = entering(&doc, (fill, fill::COLOR.index())).expect("a link");
    assert_eq!(status, LinkStatus::Invalid(types));
    assert_eq!(
        doc.graph().node(from.node).expect("a node").kind().id(),
        fill::KIND.id
    );
    assert_eq!(
        doc.graph()
            .node(fill)
            .expect("the fill")
            .input(fill::COLOR.index()),
        Some(&Value::Color(GREEN))
    );
}

#[test]
fn an_unlinked_geometry_input_gives_nothing_over_an_own_geometry() {
    let (mut doc, _, object, _, _, _) = square();
    let geometry = SocketRef::new(object, path_object::GEOMETRY.index());
    let shape = (doc.graph().link_of(doc.graph().links_into(geometry)[0]))
        .expect("a link")
        .from;
    let moving = doc.add_node(transform_geometry::KIND).expect("a modifier");
    let own = Path::rectangle(Rect::new(Point::new(0.0, 0.0), Point::new(50.0, 50.0)));
    let input = transform_geometry::GEOMETRY.index();
    set_input(
        &mut doc,
        moving,
        input,
        Value::Geometry(Geometry(Arc::new(own))),
    );
    link(&mut doc, (shape.node, shape.index), (moving, input));
    let result = transform_geometry::RESULT.index();
    link(
        &mut doc,
        (moving, result),
        (object, path_object::GEOMETRY.index()),
    );
    let user = ops::group_nodes(&mut doc, &[], &[moving], "Moved").expect("grouped");
    // Unlinked, the use gives nothing: the square is gone.
    let entering = doc.graph().links_into(SocketRef::new(user, 0))[0];
    doc.apply(Edit::Unlink(entering)).expect("unlinked");
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    assert_eq!(
        doc.graph()
            .node(put_back[0])
            .expect("the modifier")
            .input(input),
        Some(&Value::None)
    );
}

#[test]
fn a_value_an_input_cannot_hold_is_not_ungrouped() {
    // A Preview inside, which shows any value but holds none, fed by an unlinked input.
    let (mut doc, _, _, fill, _, _) = square();
    let level = doc.add_node(float::KIND).expect("a float");
    link(&mut doc, (level, 0), (fill, fill::OPACITY.index()));
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let id = group_of(&doc, user);
    let shown = (doc.add_node_in(&[id], KindRef::Static(preview::KIND))).expect("a preview");
    let input = SocketRef::new(end(&doc, id, true), 1);
    (doc.link_in(&[id], input, SocketRef::new(shown, 0))).expect("linked inside");
    let entering = doc.graph().links_into(SocketRef::new(user, 1))[0];
    doc.apply(Edit::Unlink(entering)).expect("unlinked");
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[user]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
}

#[test]
fn a_socket_needing_a_value_node_of_a_type_without_one_is_not_ungrouped() {
    let (mut doc, _, object, _, _, _) = square();
    // A group taking a whole number, turned into the opacity of a fill it gives.
    let socket = |name: &str, ty| GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    };
    let interface = Interface {
        inputs: vec![socket("Count", SocketType::Int)],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let id = doc.add_group("Count", interface).expect("a group");
    let inner = (doc.add_node_in(&[id], KindRef::Static(fill::KIND))).expect("a fill");
    let (input, output) = (end(&doc, id, true), end(&doc, id, false));
    let opacity = SocketRef::new(inner, fill::OPACITY.index());
    (doc.link_in(&[id], SocketRef::new(input, 0), opacity)).expect("linked inside");
    let painted = SocketRef::new(output, 0);
    (doc.link_in(&[id], SocketRef::new(inner, 0), painted)).expect("linked inside");
    let user = doc.use_group(id).expect("a use");
    link(&mut doc, (user, 0), (object, path_object::PAINTS.index()));
    // A number enters it, rounded: converted on both sides of an Int socket.
    let level = doc.add_node(float::KIND).expect("a float");
    set_input(&mut doc, level, 0, Value::Float(0.6));
    link(&mut doc, (level, 0), (user, 0));
    assert_eq!(
        entering(&doc, (user, 0)).map(|(_, status)| status),
        Some(LinkStatus::Valid(Conversion::FloatToInt))
    );
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[user]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
}
