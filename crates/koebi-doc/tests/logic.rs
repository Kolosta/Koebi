//! Logic nodes (#521): Boolean Math, Compare and Switch decide what the page draws, and the
//! graph alone reads them the same; a Switch passes on layers as it does numbers; a node of a
//! family takes another type in one step, keeping what still fits (ADR 0039); they mute and
//! survive a file.

mod common;

use common::{drawn, outlines, set};
use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{
    boolean_math, compare, fill, float, math, merge, path_object, switch, vector_math,
};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    BooleanMathOp, CompareOp, Document, Edit, KindRef, LinkStatus, NodeId, SocketRef, SocketType,
    SocketValue, Value, transforms,
};
use koebi_geom::Vector;

/// A document of one square `size` wide at the origin: the document, its page's stack and the
/// square.
fn square(size: f64) -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let shape = Shape::Rectangle(Vector::new(size, size));
    let square = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
    (doc, page.stack, square)
}

/// Links output `output` of `from` into input `input` of `to`.
fn link(doc: &mut Document, (from, output): (NodeId, usize), (to, input): (NodeId, usize)) {
    let (from, to) = (SocketRef::new(from, output), SocketRef::new(to, input));
    doc.link(from, to).expect("a link");
}

/// A Compare node of numbers doing `op` on `a` and `b`.
fn comparing(doc: &mut Document, op: CompareOp, a: f64, b: f64) -> NodeId {
    let node = doc.add_node(compare::float::KIND).expect("a compare node");
    set(
        doc,
        node,
        compare::float::OPERATION.index(),
        op.into_value(),
    );
    set(doc, node, compare::float::A.index(), Value::Float(a));
    set(doc, node, compare::float::B.index(), Value::Float(b));
    node
}

/// Whether `object` shows, as its fields say.
fn shown(doc: &Document, object: NodeId) -> Option<Value> {
    let visible = SocketRef::new(object, path_object::VISIBLE.index());
    transforms::input_value(doc.graph(), visible)
}

#[test]
fn a_comparison_through_boolean_math_shows_or_hides_an_object() {
    let (mut doc, _, square) = square(10.0);
    let less = comparing(&mut doc, CompareOp::LessThan, 1.0, 2.0);
    let not = doc
        .add_node(boolean_math::KIND)
        .expect("a boolean math node");
    let op = BooleanMathOp::Not.into_value();
    set(&mut doc, not, boolean_math::OPERATION.index(), op);
    link(&mut doc, (less, 0), (not, boolean_math::A.index()));
    link(&mut doc, (not, 0), (square, path_object::VISIBLE.index()));
    // 1 < 2, not: hidden, as its eye says.
    assert_eq!(shown(&doc, square), Some(Value::Bool(false)));
    assert_eq!(drawn(&doc, square), None);
    let op = CompareOp::GreaterThan.into_value();
    set(&mut doc, less, compare::float::OPERATION.index(), op);
    assert_eq!(shown(&doc, square), Some(Value::Bool(true)));
    assert!(drawn(&doc, square).is_some());
}

#[test]
fn a_switch_passes_on_the_number_it_chooses() {
    let (mut doc, _, square) = square(10.0);
    let node = doc.add_node(switch::float::KIND).expect("a switch");
    set(
        &mut doc,
        node,
        switch::float::FALSE.index(),
        Value::Float(0.25),
    );
    set(
        &mut doc,
        node,
        switch::float::TRUE.index(),
        Value::Float(0.5),
    );
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, switch::float::OUTPUT.index()),
        (square, rotation),
    );
    let turn = |doc: &Document| transforms::local(doc.graph(), square).unwrap().rotation;
    assert_eq!(turn(&doc), 0.25);
    set(
        &mut doc,
        node,
        switch::float::SWITCH.index(),
        Value::Bool(true),
    );
    assert_eq!(turn(&doc), 0.5);
    // Drawn as a square turned by its own 0.5; muted, it gives its False.
    let (mut turned, _, alone) = self::square(10.0);
    set(&mut turned, alone, rotation, Value::Float(0.5));
    assert_eq!(drawn(&doc, square), drawn(&turned, alone));
    ops::set_muted(&mut doc, node, true).expect("muted");
    assert_eq!(turn(&doc), 0.25);
}

#[test]
fn a_muted_switch_of_booleans_gives_its_false_not_its_switch() {
    // Switched on, the True side off: it gives false; muted, its False, false again, and not
    // its Switch, which is a boolean as well.
    let (mut doc, _, square) = square(10.0);
    let node = doc.add_node(switch::boolean::KIND).expect("a switch");
    set(
        &mut doc,
        node,
        switch::boolean::SWITCH.index(),
        Value::Bool(true),
    );
    set(
        &mut doc,
        node,
        switch::boolean::FALSE.index(),
        Value::Bool(false),
    );
    set(
        &mut doc,
        node,
        switch::boolean::TRUE.index(),
        Value::Bool(false),
    );
    let visible = path_object::VISIBLE.index();
    link(
        &mut doc,
        (node, switch::boolean::OUTPUT.index()),
        (square, visible),
    );
    assert_eq!(shown(&doc, square), Some(Value::Bool(false)));
    assert_eq!(drawn(&doc, square), None);
    ops::set_muted(&mut doc, node, true).expect("muted");
    assert_eq!(shown(&doc, square), Some(Value::Bool(false)));
    assert_eq!(drawn(&doc, square), None);
    // Every Switch gives its False muted.
    for &(_, kind) in switch::FAMILY.kinds {
        let output = kind.muted_input(switch::float::OUTPUT.index());
        assert_eq!(output, Some(switch::float::FALSE.index()), "{}", kind.id);
    }
}

#[test]
fn a_switch_of_layers_chooses_what_the_page_draws() {
    // A small and a large square, taken out of the stack, each into a side of the switch.
    let (mut doc, stack, small) = square(10.0);
    let large = ops::add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(30.0, 30.0)))
        .expect("a square");
    let layers = SocketRef::new(stack, merge::LAYERS.index());
    for id in doc.graph().links_into(layers).to_vec() {
        doc.apply(Edit::Unlink(id)).expect("unlinked");
    }
    let node = doc.add_node(switch::layer::KIND).expect("a switch");
    let layer = path_object::LAYER.index();
    link(
        &mut doc,
        (small, layer),
        (node, switch::layer::FALSE.index()),
    );
    link(
        &mut doc,
        (large, layer),
        (node, switch::layer::TRUE.index()),
    );
    link(&mut doc, (node, switch::layer::OUTPUT.index()), (stack, 0));
    let widths = |doc: &Document| -> Vec<f64> {
        let drawn = outlines(&mut Evaluator::new(), doc);
        drawn
            .iter()
            .map(|outline| outline.bounds().width())
            .collect()
    };
    assert_eq!(widths(&doc), [10.0]);
    set(
        &mut doc,
        node,
        switch::layer::SWITCH.index(),
        Value::Bool(true),
    );
    assert_eq!(widths(&doc), [30.0]);
}

#[test]
fn a_switch_of_paints_paints_with_the_one_it_chooses() {
    let (mut doc, _, square) = square(10.0);
    let paints = SocketRef::new(square, path_object::PAINTS.index());
    for id in doc.graph().links_into(paints).to_vec() {
        doc.apply(Edit::Unlink(id)).expect("unlinked");
    }
    let colors = [
        LinearRgba::new(1.0, 0.0, 0.0, 1.0),
        LinearRgba::new(0.0, 0.0, 1.0, 1.0),
    ];
    let node = doc.add_node(switch::paint::KIND).expect("a switch");
    for (color, side) in colors
        .into_iter()
        .zip([switch::paint::FALSE, switch::paint::TRUE])
    {
        let paint = doc.add_node(fill::KIND).expect("a fill");
        set(&mut doc, paint, fill::COLOR.index(), Value::Color(color));
        link(&mut doc, (paint, fill::PAINT.index()), (node, side.index()));
    }
    link(
        &mut doc,
        (node, switch::paint::OUTPUT.index()),
        (square, paints.index),
    );
    let painted = |doc: &Document| -> Vec<LinearRgba> {
        let program = Arc::clone(&Evaluator::new().programs(doc)[0]);
        (program.steps().iter())
            .filter_map(|step| match step {
                Step::Draw(draw) => Some(draw.color),
                _ => None,
            })
            .collect()
    };
    assert_eq!(painted(&doc), [colors[0]]);
    set(
        &mut doc,
        node,
        switch::paint::SWITCH.index(),
        Value::Bool(true),
    );
    assert_eq!(painted(&doc), [colors[1]]);
}

#[test]
fn a_switch_taking_another_type_keeps_what_still_fits_in_one_step() {
    let (mut doc, _, square) = square(10.0);
    let number = doc.add_node(float::KIND).expect("a number");
    set(&mut doc, number, float::VALUE.index(), Value::Float(0.75));
    let node = doc.add_node(switch::float::KIND).expect("a switch");
    set(
        &mut doc,
        node,
        switch::float::SWITCH.index(),
        Value::Bool(true),
    );
    set(
        &mut doc,
        node,
        switch::float::FALSE.index(),
        Value::Float(0.25),
    );
    link(&mut doc, (number, 0), (node, switch::float::TRUE.index()));
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, switch::float::OUTPUT.index()),
        (square, rotation),
    );
    ops::place_nodes(
        &mut doc,
        &[],
        &[(node, Some(koebi_geom::Point::new(40.0, 50.0)))],
    )
    .expect("placed");
    let before = doc.graph().node(node).cloned().expect("the switch");
    let steps = doc.undo_labels().count();
    // As vectors: one step; its switch kept, its sides started again, its links kept invalid.
    assert!(ops::set_data_type(&mut doc, &[], node, SocketType::Vector).expect("retyped"));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(doc.undo_labels().last(), Some("Type"));
    let retyped = doc.graph().node(node).expect("the same node");
    assert_eq!(retyped.kind().id(), switch::vector::KIND.id);
    assert_eq!(
        (retyped.name.as_str(), retyped.position),
        (before.name.as_str(), before.position)
    );
    assert_eq!(retyped.input(0), Some(&Value::Bool(true)));
    assert_eq!(retyped.input(1), Some(&Value::Vector(Vector::ZERO)));
    let statuses = doc.graph().statuses();
    let links: Vec<_> = doc.graph().links_of(node).map(|link| link.id).collect();
    assert_eq!(links.len(), 2);
    assert!(
        links
            .iter()
            .all(|id| !matches!(statuses.get(id), Some(LinkStatus::Valid(_))))
    );
    // The square's rotation falls back to its own; undo puts the switch of numbers back.
    assert_eq!(
        transforms::local(doc.graph(), square).unwrap().rotation,
        0.0
    );
    assert!(doc.undo());
    assert_eq!(doc.graph().node(node), Some(&before));
    assert_eq!(
        transforms::local(doc.graph(), square).unwrap().rotation,
        0.75
    );
    // Its own type again changes nothing, and no step.
    assert!(!ops::set_data_type(&mut doc, &[], node, SocketType::Float).expect("as it is"));
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn a_compare_taking_another_type_drops_the_links_of_sockets_it_lacks() {
    let (mut doc, _, square) = square(10.0);
    let node = doc.add_node(compare::vector::KIND).expect("a compare node");
    let op = CompareOp::Equal.into_value();
    set(
        &mut doc,
        node,
        compare::vector::OPERATION.index(),
        op.clone(),
    );
    let number = doc.add_node(float::KIND).expect("a number");
    link(&mut doc, (number, 0), (node, compare::vector::C.index()));
    link(&mut doc, (node, 0), (square, path_object::VISIBLE.index()));
    // Numbers have no C: its link goes; Operation, A and B stay; the result still drives.
    ops::set_data_type(&mut doc, &[], node, SocketType::Float).expect("retyped");
    let retyped = doc.graph().node(node).expect("the same node");
    assert_eq!(retyped.input(compare::float::OPERATION.index()), Some(&op));
    assert_eq!(doc.graph().links_of(node).count(), 1);
    // Undone, the C link comes back; redone, it goes again.
    let c = SocketRef::new(node, compare::vector::C.index());
    assert!(doc.undo());
    assert_eq!(doc.graph().links_into(c).len(), 1);
    assert!(doc.redo());
    assert_eq!(doc.graph().links_of(node).count(), 1);
    // 0 = 0 within the Epsilon: shown.
    assert_eq!(shown(&doc, square), Some(Value::Bool(true)));
    // Colors compare otherwise: their operation starts again.
    ops::set_data_type(&mut doc, &[], node, SocketType::Color).expect("retyped");
    let retyped = doc.graph().node(node).expect("the same node");
    assert_ne!(retyped.input(0), Some(&op));
    // A type the family lacks, or a node of no family, changes nothing.
    assert!(ops::set_data_type(&mut doc, &[], node, SocketType::Layer).is_err());
    assert!(ops::set_data_type(&mut doc, &[], number, SocketType::Int).is_err());
}

#[test]
fn a_switch_evaluates_the_side_it_chooses_alone() {
    // A Math node on the False side, a Vector Math node's length on the True side.
    let (mut doc, _, square) = square(10.0);
    let node = doc.add_node(switch::float::KIND).expect("a switch");
    let math = doc.add_node(math::KIND).expect("a math node");
    let vectors = doc.add_node(vector_math::KIND).expect("a vector math node");
    link(
        &mut doc,
        (math, math::VALUE.index()),
        (node, switch::float::FALSE.index()),
    );
    link(
        &mut doc,
        (vectors, vector_math::VALUE.index()),
        (node, switch::float::TRUE.index()),
    );
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, switch::float::OUTPUT.index()),
        (square, rotation),
    );
    let mut evaluator = Evaluator::new();
    let mut evaluated = |doc: &Document| {
        evaluator.reset_stats();
        evaluator.programs(doc);
        let stats = &evaluator.stats;
        (stats.of(math::KIND.id), stats.of(vector_math::KIND.id))
    };
    let (maths, vector_maths) = evaluated(&doc);
    assert!(maths > 0);
    assert_eq!(vector_maths, 0);
    set(
        &mut doc,
        node,
        switch::float::SWITCH.index(),
        Value::Bool(true),
    );
    let (maths, vector_maths) = evaluated(&doc);
    assert_eq!(maths, 0);
    assert!(vector_maths > 0);
}

#[test]
fn a_node_inside_a_node_group_takes_another_type_there() {
    let (mut doc, _, square) = square(10.0);
    let node = doc.add_node(switch::float::KIND).expect("a switch");
    let rotation = path_object::ROTATION.index();
    link(
        &mut doc,
        (node, switch::float::OUTPUT.index()),
        (square, rotation),
    );
    let user = ops::group_nodes(&mut doc, &[], &[node], "Pick").expect("grouped");
    let at = match doc.graph().node(user).map(koebi_doc::Node::kind) {
        Some(KindRef::Group { group, .. }) => [*group],
        kind => panic!("a use: {kind:?}"),
    };
    let kind_inside = |doc: &Document| -> Vec<&str> {
        let inside = doc.graph_at(&at).expect("the group's graph");
        (inside.nodes())
            .filter_map(|node| match node.kind() {
                KindRef::Static(kind) if kind.name == "Switch" => Some(kind.id),
                _ => None,
            })
            .collect()
    };
    assert_eq!(kind_inside(&doc), [switch::float::KIND.id]);
    let inside = doc.graph_at(&at).expect("the group's graph");
    let inner = (inside.nodes())
        .find(|node| matches!(node.kind(), KindRef::Static(kind) if kind.name == "Switch"))
        .map(koebi_doc::Node::id)
        .expect("the switch inside");
    // Not in the top graph: there, it is no node.
    assert!(ops::set_data_type(&mut doc, &[], inner, SocketType::Vector).is_err());
    assert!(ops::set_data_type(&mut doc, &at, inner, SocketType::Vector).expect("retyped"));
    assert_eq!(kind_inside(&doc), [switch::vector::KIND.id]);
    assert!(doc.undo());
    assert_eq!(kind_inside(&doc), [switch::float::KIND.id]);
}

#[test]
fn logic_nodes_survive_a_file() {
    let (mut doc, _, square) = square(10.0);
    let less = comparing(&mut doc, CompareOp::LessEqual, 3.0, 2.0);
    let node = doc.add_node(switch::color::KIND).expect("a switch");
    link(&mut doc, (less, 0), (node, switch::color::SWITCH.index()));
    let boolean = doc
        .add_node(boolean_math::KIND)
        .expect("a boolean math node");
    let op = BooleanMathOp::Xnor.into_value();
    set(&mut doc, boolean, boolean_math::OPERATION.index(), op);
    link(
        &mut doc,
        (boolean, 0),
        (square, path_object::VISIBLE.index()),
    );
    let saved = DocumentFile {
        document: doc,
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    };
    let bytes = file::write(&saved);
    let (opened, issues) = file::read(&bytes).expect("it opens");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(file::write(&opened), bytes);
}
