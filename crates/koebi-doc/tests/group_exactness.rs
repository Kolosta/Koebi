//! Grouping and ungrouping nodes exactly (`ops::group_nodes`, `ops::ungroup_nodes`, ADR 0036):
//! every link keeps its status through either, conversions on both sides of an interface stay
//! as a value node, links keep their places and their invalid links, and what cannot stay exact
//! is refused, changing nothing.

mod common;

use common::grouping::{
    assert_refused, entering, group_of, link, paints, programs, set_input, square, state, uses,
};
use koebi_core::LinearRgba;
use koebi_doc::kinds::{color, fill, float, path_object, stroke, vector};
use koebi_doc::ops::{self, OpError};
use koebi_doc::transforms;
use koebi_doc::{
    Conversion, Document, Edit, Invalid, KindRef, LinkStatus, NodeId, SocketRef, SocketType, Value,
};
use koebi_geom::{Affine, Vector};

const GREEN: LinearRgba = LinearRgba::new(0.0, 1.0, 0.0, 1.0);

/// A valid link of `conversion`.
const fn valid(conversion: Conversion) -> LinkStatus {
    LinkStatus::Valid(conversion)
}

/// The output of a fill's color, passed through.
fn fill_color_out() -> usize {
    fill::KIND
        .pass_through_of(fill::COLOR.index())
        .expect("a pass-through")
}

#[test]
fn a_cycle_the_use_would_close_is_refused() {
    // A node outside between two grouped ones: the use would feed it and be fed by it.
    let (mut doc, _, _, fill, stroke, _) = square();
    let middle = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (fill, fill_color_out()), (middle, 0));
    link(&mut doc, (middle, 0), (stroke, stroke::COLOR.index()));
    let before = state(&doc);
    let grouped = ops::group_nodes(&mut doc, &[], &[fill, stroke], "Paints");
    assert_refused(&doc, &before, &grouped, &OpError::Inexact);
    // A fill whose color, passed through, comes back as its opacity: its use reads all its
    // inputs for each of its outputs.
    let (mut doc, _, _, fill, _, _) = square();
    let middle = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (fill, fill_color_out()), (middle, 0));
    link(&mut doc, (middle, 0), (fill, fill::OPACITY.index()));
    let before = state(&doc);
    let grouped = ops::group_nodes(&mut doc, &[], &[fill], "Fill");
    assert_refused(&doc, &before, &grouped, &OpError::Inexact);
}

#[test]
fn a_cycle_among_grouped_nodes_keeps_its_invalid_link() {
    let (mut doc, _, _, fill, _, _) = square();
    let red = doc.add_node(color::KIND).expect("a color");
    set_input(
        &mut doc,
        red,
        0,
        Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
    );
    let blue = doc.add_node(color::KIND).expect("a color");
    set_input(
        &mut doc,
        blue,
        0,
        Value::Color(LinearRgba::new(0.0, 0.0, 1.0, 1.0)),
    );
    link(&mut doc, (red, 0), (blue, 0));
    // The newest link of the cycle is the invalid one: red keeps its own color.
    link(&mut doc, (blue, 0), (red, 0));
    link(&mut doc, (red, 0), (fill, fill::COLOR.index()));
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[], &[red, blue], "Cycle").expect("grouped");
    assert_eq!(programs(&doc), drawn);
    ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn an_input_of_the_interface_is_named_after_the_grouped_input_it_feeds() {
    let (mut doc, _, _, fill, stroke, _) = square();
    let width = doc.add_node(float::KIND).expect("a float");
    // The stroke's width is linked first, but the stroke stays out.
    link(&mut doc, (width, 0), (stroke, stroke::WIDTH.index()));
    link(&mut doc, (width, 0), (fill, fill::OPACITY.index()));
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let group = doc.graph().group(group_of(&doc, user)).expect("the group");
    let names: Vec<&str> = (group.interface.inputs.iter())
        .map(|socket| socket.name.as_str())
        .collect();
    assert_eq!(names, ["Color", "Opacity"]);
}

#[test]
fn an_unlinked_group_output_gives_its_value_converted_when_ungrouped() {
    let (mut doc, _, _, fill, _, _) = square();
    let level = doc.add_node(float::KIND).expect("a float");
    set_input(&mut doc, level, 0, Value::Float(0.25));
    link(&mut doc, (level, 0), (fill, fill::COLOR.index()));
    let user = ops::group_nodes(&mut doc, &[], &[level], "Level").expect("grouped");
    // Inside, Group Output takes its own value, which the link out turns into a gray.
    let id = group_of(&doc, user);
    let inner = &doc.graph().group(id).expect("the group").graph;
    let output = (inner.nodes())
        .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
        .map(koebi_doc::Node::id)
        .expect("a Group Output");
    let feeding = inner.links_into(SocketRef::new(output, 0))[0];
    for edit in [
        Edit::Unlink(feeding),
        Edit::SetInput {
            node: output,
            index: 0,
            value: Value::Float(0.5),
        },
    ] {
        doc.apply(Edit::InGroup {
            id,
            edit: Box::new(edit),
        })
        .expect("edited inside");
    }
    let drawn = programs(&doc);
    ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    let gray = Value::Color(LinearRgba::new(0.5, 0.5, 0.5, 1.0));
    assert_eq!(
        doc.graph()
            .node(fill)
            .expect("the fill")
            .input(fill::COLOR.index()),
        Some(&gray)
    );
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn conversions_on_both_sides_of_an_input_keep_a_value_node() {
    let (mut doc, _, _, fill, _, _) = square();
    let level = doc.add_node(float::KIND).expect("a float");
    link(&mut doc, (level, 0), (fill, fill::COLOR.index()));
    link(&mut doc, (level, 0), (fill, fill::OPACITY.index()));
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    // A color enters the number the group takes, which it turns into a gray inside.
    let red = doc.add_node(color::KIND).expect("a color");
    set_input(
        &mut doc,
        red,
        0,
        Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
    );
    link(&mut doc, (red, 0), (user, 0));
    let grouped = doc.graph().clone();
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    let [copy, kept] = put_back[..] else {
        panic!("the fill and a value node: {put_back:?}");
    };
    let graph = doc.graph();
    let node = graph.node(kept).expect("the value node");
    assert_eq!(node.kind().id(), float::KIND.id);
    assert_eq!(node.name, "Color");
    let out = SocketRef::new(kept, 0);
    let luminance = valid(Conversion::Luminance);
    assert_eq!(
        entering(&doc, (kept, 0)),
        Some((SocketRef::new(red, 0), luminance))
    );
    let gray = valid(Conversion::Gray);
    assert_eq!(
        entering(&doc, (copy, fill::COLOR.index())),
        Some((out, gray))
    );
    let same = valid(Conversion::Same);
    assert_eq!(
        entering(&doc, (copy, fill::OPACITY.index())),
        Some((out, same))
    );
    assert!(doc.undo());
    assert_eq!(*doc.graph(), grouped);
}

#[test]
fn conversions_on_both_sides_of_an_output_keep_a_value_node() {
    let (mut doc, _, _, fill, stroke, source) = square();
    link(&mut doc, (source, 0), (stroke, stroke::WIDTH.index()));
    let user = ops::group_nodes(&mut doc, &[], &[source], "Source").expect("grouped");
    // Inside, a number turned into a gray gives the group's color.
    let id = group_of(&doc, user);
    let level = doc
        .add_node_in(&[id], KindRef::Static(float::KIND))
        .expect("a float");
    doc.apply(Edit::InGroup {
        id,
        edit: Box::new(Edit::SetInput {
            node: level,
            index: 0,
            value: Value::Float(0.3),
        }),
    })
    .expect("set");
    let inner = &doc.graph().group(id).expect("the group").graph;
    let output = (inner.nodes())
        .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
        .map(koebi_doc::Node::id)
        .expect("a Group Output");
    (doc.link_in(&[id], SocketRef::new(level, 0), SocketRef::new(output, 0)))
        .expect("linked inside");
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    let (from, status) = entering(&doc, (fill, fill::COLOR.index())).expect("a link");
    assert_eq!(status, valid(Conversion::Same));
    let kept = from.node;
    assert!(put_back.contains(&kept));
    assert_eq!(
        doc.graph().node(kept).expect("a node").kind().id(),
        color::KIND.id
    );
    assert_eq!(
        entering(&doc, (stroke, stroke::WIDTH.index())),
        Some((from, valid(Conversion::Luminance)))
    );
    let (into, status) = entering(&doc, (kept, 0)).expect("a link");
    assert_eq!(status, valid(Conversion::Gray));
    assert_eq!(
        doc.graph().node(into.node).expect("a node").kind().id(),
        float::KIND.id
    );
}

#[test]
fn an_invalid_link_into_a_use_is_kept_linking_directly() {
    let (mut doc, _, _, fill, stroke, _) = square();
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    // A paint cannot be a color: the use takes its own.
    set_input(&mut doc, user, 0, Value::Color(GREEN));
    link(&mut doc, (stroke, stroke::PAINT.index()), (user, 0));
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    let copy = put_back[0];
    let types = Invalid::Types {
        from: SocketType::Paint,
        to: SocketType::Color,
    };
    assert_eq!(
        entering(&doc, (copy, fill::COLOR.index())),
        Some((
            SocketRef::new(stroke, stroke::PAINT.index()),
            LinkStatus::Invalid(types)
        ))
    );
    assert_eq!(
        doc.graph()
            .node(copy)
            .expect("the fill")
            .input(fill::COLOR.index()),
        Some(&Value::Color(GREEN))
    );
}

#[test]
fn a_paint_between_others_keeps_its_place() {
    let (mut doc, _, object, fill, stroke, _) = square();
    let last = ops::add_stroke(&mut doc, object).expect("a stroke");
    assert_eq!(paints(&doc, object), [fill, stroke, last]);
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[], &[stroke], "Stroke").expect("grouped");
    assert_eq!(paints(&doc, object), [fill, user, last]);
    assert_eq!(programs(&doc), drawn);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(paints(&doc, object), [fill, put_back[0], last]);
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn an_output_left_unlinked_inside_leaves_the_other_paints_in_place() {
    let (mut doc, _, object, fill, stroke, _) = square();
    let second = ops::add_stroke(&mut doc, object).expect("a stroke");
    let last = ops::add_stroke(&mut doc, object).expect("a stroke");
    let user = ops::group_nodes(&mut doc, &[], &[stroke, second], "Strokes").expect("grouped");
    assert_eq!(paints(&doc, object), [fill, user, user, last]);
    // Inside, the first stroke no longer gives the group's first paint: that one is nothing.
    let id = group_of(&doc, user);
    let inner = &doc.graph().group(id).expect("the group").graph;
    let output = (inner.nodes())
        .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
        .map(koebi_doc::Node::id)
        .expect("a Group Output");
    let feeding = inner.links_into(SocketRef::new(output, 0))[0];
    doc.apply(Edit::InGroup {
        id,
        edit: Box::new(Edit::Unlink(feeding)),
    })
    .expect("unlinked inside");
    let drawn = programs(&doc);
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    let copy = (put_back.iter().copied())
        .find(|&node| paints(&doc, object).contains(&node))
        .expect("the second stroke");
    assert_eq!(paints(&doc, object), [fill, copy, last]);
    assert_eq!(programs(&doc), drawn);
}

#[test]
fn an_output_feeding_several_inputs_and_uses_of_several_outputs_ungroup_back() {
    let (mut doc, _, object, fill, stroke, source) = square();
    let last = ops::add_stroke(&mut doc, object).expect("a stroke");
    link(&mut doc, (source, 0), (stroke, stroke::COLOR.index()));
    link(&mut doc, (source, 0), (last, stroke::COLOR.index()));
    let before = doc.graph().clone();
    let drawn = programs(&doc);
    let user = ops::group_nodes(&mut doc, &[], &[source, fill], "Fill").expect("grouped");
    let kind = doc.graph().node(user).expect("the use").kind().clone();
    assert_eq!((kind.input_count(), kind.output_count()), (0, 2));
    assert_eq!(programs(&doc), drawn);
    let grouped = doc.graph().clone();
    ops::ungroup_nodes(&mut doc, &[], &[user]).expect("ungrouped");
    assert_eq!(programs(&doc), drawn);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), grouped);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
}

#[test]
fn uses_linked_to_one_another_ungroup_together() {
    let (mut doc, _, _, fill, _, source) = square();
    let painting = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let giving = ops::group_nodes(&mut doc, &[], &[source], "Source").expect("grouped");
    assert_eq!(
        entering(&doc, (painting, 0)).map(|(from, _)| from.node),
        Some(giving)
    );
    let drawn = programs(&doc);
    let before = doc.graph().clone();
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[painting, giving]).expect("ungrouped");
    assert_eq!(put_back.len(), 2);
    assert_eq!(uses(&doc), []);
    assert_eq!(doc.graph().groups().count(), 0);
    assert_eq!(programs(&doc), drawn);
    assert_eq!(doc.undo_labels().last(), Some("Ungroup Nodes"));
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
}

/// A fill whose color, passed through, feeds the stroke, and whose opacity comes from a Float
/// node, grouped: the document, the fill's use and the use's color output.
fn passing_fill() -> (Document, NodeId, usize) {
    let (mut doc, _, _, fill, stroke, _) = square();
    let level = doc.add_node(float::KIND).expect("a float");
    link(&mut doc, (level, 0), (fill, fill::OPACITY.index()));
    link(
        &mut doc,
        (fill, fill_color_out()),
        (stroke, stroke::COLOR.index()),
    );
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let kind = doc.graph().node(user).expect("the use").kind().clone();
    let output = (0..kind.output_count())
        .find(|&index| kind.output(index) == Some(SocketType::Color))
        .expect("a color output");
    (doc, user, output)
}

#[test]
fn a_cycle_through_a_use_is_not_ungrouped() {
    // The use's color enters it again.
    let (mut doc, user, output) = passing_fill();
    link(&mut doc, (user, output), (user, 0));
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[user]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
    // The use's color comes back as its opacity: the use reads all its inputs for each of its
    // outputs, the fill's color does not read its opacity. Ungrouped, the link the cycle makes
    // invalid would become valid.
    let (mut doc, user, output) = passing_fill();
    let middle = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (user, output), (middle, 0));
    link(&mut doc, (middle, 0), (user, 1));
    let status = entering(&doc, (user, 1)).map(|(_, status)| status);
    assert_eq!(status, Some(LinkStatus::Invalid(Invalid::Cycle)));
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[user]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
}

/// Ungrouping a use may change the links between the others ungrouped with it: here the first
/// breaks a cycle running through the two others, which would make its invalid link valid.
#[test]
fn ungrouping_a_use_that_breaks_a_cycle_through_the_others_is_refused() {
    let (mut doc, _, _, fill, stroke, source) = square();
    // The first group gives a red color and takes another, nothing inside joining them.
    let red = doc.add_node(color::KIND).expect("a color");
    set_input(
        &mut doc,
        red,
        0,
        Value::Color(LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
    );
    link(&mut doc, (red, 0), (stroke, stroke::COLOR.index()));
    let taken = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (source, 0), (taken, 0));
    let first = ops::group_nodes(&mut doc, &[], &[red, taken], "First").expect("grouped");
    // The second passes its color through a Color node.
    let passing = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (source, 0), (passing, 0));
    let fed = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (passing, 0), (fed, 0));
    let second = ops::group_nodes(&mut doc, &[], &[passing], "Second").expect("grouped");
    // The third is the fill, its color passed through.
    let through = doc.add_node(color::KIND).expect("a color");
    link(&mut doc, (fill, fill_color_out()), (through, 0));
    let third = ops::group_nodes(&mut doc, &[], &[fill], "Third").expect("grouped");
    assert!(first < second && second < third);
    let kind = doc.graph().node(third).expect("the use").kind().clone();
    let output = (0..kind.output_count())
        .find(|&index| kind.output(index) == Some(SocketType::Color))
        .expect("a color output");
    link(&mut doc, (third, output), (first, 0));
    link(&mut doc, (first, 0), (second, 0));
    link(&mut doc, (second, 0), (third, 0));
    let status = entering(&doc, (third, 0)).map(|(_, status)| status);
    assert_eq!(status, Some(LinkStatus::Invalid(Invalid::Cycle)));
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[first, second, third]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
}

/// The editors place objects from the values the graph alone decides: a use gives what its
/// group gives, so grouping what drives a placement moves nothing in them.
#[test]
fn a_grouped_node_driving_a_location_still_places_its_object() {
    let (mut doc, _, object, _, _, _) = square();
    let place = doc.add_node(vector::KIND).expect("a vector");
    set_input(&mut doc, place, 0, Value::Vector(Vector::new(50.0, 20.0)));
    let driving = doc.add_node(vector::KIND).expect("a vector");
    link(&mut doc, (place, 0), (driving, 0));
    link(
        &mut doc,
        (driving, 0),
        (object, path_object::LOCATION.index()),
    );
    let world = transforms::world(doc.graph(), object);
    assert_eq!(world, Affine::translate(Vector::new(50.0, 20.0)));
    // The use reads the vector entering it through its Group Input.
    let user = ops::group_nodes(&mut doc, &[], &[driving], "Place").expect("grouped");
    assert_eq!(
        entering(&doc, (object, path_object::LOCATION.index())).map(|(from, _)| from.node),
        Some(user)
    );
    assert_eq!(transforms::world(doc.graph(), object), world);
    let location = SocketRef::new(object, path_object::LOCATION.index());
    assert_eq!(
        transforms::input_value(doc.graph(), location),
        Some(Value::Vector(Vector::new(50.0, 20.0)))
    );
    // And what its group gives inside.
    let all = ops::group_nodes(&mut doc, &[], &[place, user], "All").expect("grouped");
    assert!(uses(&doc).contains(&all));
    assert_eq!(transforms::world(doc.graph(), object), world);
}

#[test]
fn a_muted_use_is_not_ungrouped_nor_those_with_it() {
    let (mut doc, _, _, fill, stroke, _) = square();
    let painting = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let muted = ops::group_nodes(&mut doc, &[], &[stroke], "Stroke").expect("grouped");
    ops::mute_nodes(&mut doc, &[], &[muted], true).expect("muted");
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[painting, muted]);
    assert_refused(&doc, &before, &ungrouped, &OpError::Inexact);
}

#[test]
fn ungrouping_passes_over_nodes_that_use_no_group() {
    let (mut doc, _, object, fill, stroke, _) = square();
    let before = state(&doc);
    let ungrouped = ops::ungroup_nodes(&mut doc, &[], &[fill, object]);
    assert_refused(&doc, &before, &ungrouped, &OpError::NothingToUngroup);
    let user = ops::group_nodes(&mut doc, &[], &[fill], "Fill").expect("grouped");
    let put_back = ops::ungroup_nodes(&mut doc, &[], &[stroke, user]).expect("ungrouped");
    assert_eq!(put_back.len(), 1);
    assert_eq!(doc.selection().nodes(), put_back);
    assert_eq!(
        ops::ungroup_nodes(&mut doc, &[], &[NodeId(u64::MAX)]),
        Err(OpError::NoNode(NodeId(u64::MAX)))
    );
}

#[test]
fn an_empty_stack_a_page_holds_stays_out_of_groups() {
    let (mut doc, page) = ops::new_document().expect("a document");
    assert!(!ops::can_group(doc.graph(), page.stack));
    let before = state(&doc);
    let grouped = ops::group_nodes(&mut doc, &[], &[page.stack], "Stack");
    assert_refused(&doc, &before, &grouped, &OpError::NothingToGroup);
}
