//! Uses of node groups evaluated in scopes of their own (ADR 0036): what they give is what
//! their nodes gave in their place, and an edit inside a group, or of what enters a use,
//! evaluates again only what depends on it. Documents are built from graphs here, since no
//! edit makes groups yet.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_geom::Vector;

use crate::Document;
use crate::eval::{Draw, Evaluator, Program, Step};
use crate::graph::{
    Graph, GroupId, GroupSocket, Interface, KindRef, Link, MergeEntry, NodeId, Settings, SocketRef,
};
use crate::kinds::{along_path, array, color, fill, merge, path_object, rectangle};
use crate::ops::{Shape, add_shape, new_document};
use crate::value::{Quantity, SocketType, Value};

mod lexical;

const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
const BLUE: LinearRgba = LinearRgba::new(0.0, 0.0, 1.0, 1.0);
const GREEN: LinearRgba = LinearRgba::new(0.0, 1.0, 0.0, 1.0);

/// A page with a 10 by 10 square: the document, the page's stack, the square and its fill.
fn square() -> (Document, NodeId, NodeId, NodeId) {
    let (mut doc, page) = new_document().unwrap();
    let object = add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let fill = paints(doc.graph(), object)[0];
    (doc, page.stack, object, fill)
}

/// The nodes linked into `object`'s paints, in order.
fn paints(graph: &Graph, object: NodeId) -> Vec<NodeId> {
    graph
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))
        .iter()
        .filter_map(|id| graph.link_of(*id))
        .map(|link| link.from.node)
        .collect()
}

/// `doc` with `graph` as its graph, as an edit would leave it.
fn with(doc: &Document, graph: Graph) -> Document {
    let (_, collections, swatches, setup) = doc.content();
    Document::restored(graph, collections.clone(), swatches.clone(), setup)
}

/// The programs of `doc` from `evaluator` kept across changes, which a fresh evaluator gives
/// too.
fn programs(evaluator: &mut Evaluator, doc: &Document) -> Vec<Arc<Program>> {
    let kept = evaluator.programs(doc).to_vec();
    assert_eq!(kept, Evaluator::new().programs(doc).to_vec());
    kept
}

/// The color and opacity of each draw of `programs`.
fn drawn(programs: &[Arc<Program>]) -> Vec<(LinearRgba, f64)> {
    programs
        .iter()
        .flat_map(|program| program.steps())
        .filter_map(|step| match step {
            Step::Draw(Draw { color, opacity, .. }) => Some((*color, *opacity)),
            _ => None,
        })
        .collect()
}

fn socket(name: &str, ty: SocketType) -> GroupSocket {
    GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    }
}

/// The Group Input and Group Output nodes of a group's `graph`.
fn ends(graph: &Graph) -> (NodeId, NodeId) {
    let find = |input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => input,
                KindRef::GroupOutput(_) => !input,
                _ => false,
            })
            .map(crate::Node::id)
            .unwrap()
    };
    (find(true), find(false))
}

/// A group painting a fill of the color entering it: its id, and the fill inside.
fn fill_group(graph: &mut Graph) -> (GroupId, NodeId) {
    let interface = Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let id = graph.add_group("Tinted", interface);
    let inner = &mut graph.group_mut(id).unwrap().graph;
    let (input, output) = ends(inner);
    let fill = inner.add(KindRef::Static(fill::KIND), "Fill");
    inner
        .link(
            SocketRef::new(input, 0),
            SocketRef::new(fill, fill::COLOR.index()),
        )
        .unwrap();
    inner
        .link(
            SocketRef::new(fill, fill::PAINT.index()),
            SocketRef::new(output, 0),
        )
        .unwrap();
    (id, fill)
}

/// A Color node of `color`.
fn color_node(graph: &mut Graph, color: LinearRgba) -> NodeId {
    let node = graph.add(KindRef::Static(color::KIND), "Color");
    graph
        .set_input(node, color::COLOR.index(), Value::Color(color))
        .unwrap();
    node
}

/// `object`'s paint `paint` replaced by a use of `group` fed by a Color node of `color`: the
/// use and the Color node.
fn painted_by(
    graph: &mut Graph,
    (object, paint): (NodeId, NodeId),
    group: GroupId,
    color: LinearRgba,
) -> (NodeId, NodeId) {
    let source = color_node(graph, color);
    let user = graph.use_group(group).unwrap();
    graph
        .link(SocketRef::new(source, 0), SocketRef::new(user, 0))
        .unwrap();
    graph.remove(paint).unwrap();
    graph
        .link(
            SocketRef::new(user, 0),
            SocketRef::new(object, path_object::PAINTS.index()),
        )
        .unwrap();
    (user, source)
}

#[test]
fn a_use_draws_what_its_nodes_drew_in_its_place() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    graph
        .set_input(paint, fill::COLOR.index(), Value::Color(RED))
        .unwrap();
    let direct = with(&doc, graph.clone());
    let (group, _) = fill_group(&mut graph);
    painted_by(&mut graph, (object, paint), group, RED);
    let grouped = with(&doc, graph);
    let expected = programs(&mut Evaluator::new(), &direct);
    assert_eq!(drawn(&expected), [(RED, 1.0)]);
    assert_eq!(programs(&mut Evaluator::new(), &grouped), expected);
}

#[test]
fn an_edit_inside_a_group_evaluates_again_only_what_depends_on_it() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (group, inner) = fill_group(&mut graph);
    painted_by(&mut graph, (object, paint), group, RED);
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 1.0)]
    );
    let inside = &mut graph.group_mut(group).unwrap().graph;
    inside
        .set_input(inner, fill::OPACITY.index(), Value::Float(0.5))
        .unwrap();
    evaluator.reset_stats();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(RED, 0.5)]
    );
    // The fill inside and what reads it, not the color entering the use.
    assert_eq!(evaluator.stats.of(fill::KIND.id), 1);
    assert_eq!(evaluator.stats.of("koebi.group"), 1);
    assert_eq!(evaluator.stats.of(color::KIND.id), 0);
    assert_eq!(evaluator.stats.of("koebi.group.input"), 0);
}

#[test]
fn what_enters_a_use_evaluates_again_only_what_reads_it_inside() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    // Two paints out: a fill of the color entering it, and a fill of its own.
    let interface = Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![
            socket("Tinted", SocketType::Paint),
            socket("Own", SocketType::Paint),
        ],
    };
    let group = graph.add_group("Two", interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (input, output) = ends(inside);
    let tinted = inside.add(KindRef::Static(fill::KIND), "Tinted");
    let own = inside.add(KindRef::Static(fill::KIND), "Own");
    inside
        .set_input(own, fill::COLOR.index(), Value::Color(GREEN))
        .unwrap();
    inside
        .link(
            SocketRef::new(input, 0),
            SocketRef::new(tinted, fill::COLOR.index()),
        )
        .unwrap();
    for (index, paint) in [tinted, own].into_iter().enumerate() {
        inside
            .link(
                SocketRef::new(paint, fill::PAINT.index()),
                SocketRef::new(output, index),
            )
            .unwrap();
    }
    let (user, source) = painted_by(&mut graph, (object, paint), group, RED);
    graph
        .link(
            SocketRef::new(user, 1),
            SocketRef::new(object, path_object::PAINTS.index()),
        )
        .unwrap();
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 1.0), (GREEN, 1.0)]
    );
    graph
        .set_input(source, color::COLOR.index(), Value::Color(BLUE))
        .unwrap();
    evaluator.reset_stats();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(BLUE, 1.0), (GREEN, 1.0)]
    );
    // The fill that reads the color, not the other.
    assert_eq!(evaluator.stats.of(fill::KIND.id), 1);
    assert_eq!(evaluator.stats.of("koebi.group.input"), 1);
}

#[test]
fn two_uses_of_one_group_keep_scopes_of_their_own() {
    let (doc, stack, first, paint) = square();
    let mut doc = doc;
    let second = add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(4.0, 4.0))).unwrap();
    let second_paint = paints(doc.graph(), second)[0];
    let mut graph = doc.graph().clone();
    let (group, _) = fill_group(&mut graph);
    painted_by(&mut graph, (first, paint), group, RED);
    let (_, source) = painted_by(&mut graph, (second, second_paint), group, BLUE);
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 1.0), (BLUE, 1.0)]
    );
    graph
        .set_input(source, color::COLOR.index(), Value::Color(GREEN))
        .unwrap();
    evaluator.reset_stats();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(RED, 1.0), (GREEN, 1.0)]
    );
    assert_eq!(evaluator.stats.of(fill::KIND.id), 1);
}

#[test]
fn a_use_inside_a_group_evaluates_in_a_scope_inside_its_own() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (tinted, fill) = fill_group(&mut graph);
    let interface = Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let outer = graph.add_group("Outer", interface);
    // Groups are the document's: a use inside one finds the top graph's.
    let used = Arc::clone(&doc_group(&graph, tinted).interface);
    let inside = &mut graph.group_mut(outer).unwrap().graph;
    let (input, output) = ends(inside);
    let user = inside.add(
        KindRef::Group {
            group: tinted,
            interface: used,
        },
        "Tinted",
    );
    inside
        .link(SocketRef::new(input, 0), SocketRef::new(user, 0))
        .unwrap();
    inside
        .link(SocketRef::new(user, 0), SocketRef::new(output, 0))
        .unwrap();
    painted_by(&mut graph, (object, paint), outer, RED);
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 1.0)]
    );
    // An edit of the group used inside reaches the outer use, through the inner one.
    let inside = &mut graph.group_mut(tinted).unwrap().graph;
    inside
        .set_input(fill, fill::OPACITY.index(), Value::Float(0.25))
        .unwrap();
    evaluator.reset_stats();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 0.25)]
    );
    assert_eq!(evaluator.stats.of(fill::KIND.id), 1);
    assert_eq!(evaluator.stats.of("koebi.group"), 2);
    assert_eq!(evaluator.stats.of("koebi.group.input"), 0);
    // What enters the outer use reaches the fill inside the inner one.
    let source = graph
        .nodes()
        .find(|node| node.kind().id() == color::KIND.id)
        .map(crate::Node::id)
        .unwrap();
    graph
        .set_input(source, color::COLOR.index(), Value::Color(BLUE))
        .unwrap();
    evaluator.reset_stats();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(BLUE, 0.25)]
    );
    assert_eq!(evaluator.stats.of(fill::KIND.id), 1);
    assert_eq!(evaluator.stats.of("koebi.group.input"), 2);
}

fn doc_group(graph: &Graph, id: GroupId) -> &crate::graph::NodeGroup {
    graph.group(id).unwrap()
}

#[test]
fn a_use_inside_its_own_group_gives_nothing() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (group, _) = fill_group(&mut graph);
    let interface = Arc::clone(&doc_group(&graph, group).interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (input, output) = ends(inside);
    // Its paint out comes from a use of itself, as a damaged file could hold it.
    let paint_link = inside.links_into(SocketRef::new(output, 0))[0];
    inside.unlink(paint_link).unwrap();
    let itself = inside.add(KindRef::Group { group, interface }, "Itself");
    inside
        .link(SocketRef::new(input, 0), SocketRef::new(itself, 0))
        .unwrap();
    inside
        .link(SocketRef::new(itself, 0), SocketRef::new(output, 0))
        .unwrap();
    painted_by(&mut graph, (object, paint), group, RED);
    assert_eq!(
        drawn(&programs(&mut Evaluator::new(), &with(&doc, graph))),
        []
    );
}

#[test]
fn objects_inside_a_group_draw_nothing() {
    let (doc, stack, _, _) = square();
    let mut graph = doc.graph().clone();
    let interface = Interface {
        inputs: Vec::new(),
        outputs: vec![socket("Layer", SocketType::Layer)],
    };
    let group = graph.add_group("Square", interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (_, output) = ends(inside);
    let shape = inside.add(KindRef::Static(rectangle::KIND), "Rectangle");
    let fill = inside.add(KindRef::Static(fill::KIND), "Fill");
    let object = inside.add(KindRef::Static(path_object::KIND), "Square");
    let links = [
        (
            SocketRef::new(shape, rectangle::GEOMETRY.index()),
            SocketRef::new(object, path_object::GEOMETRY.index()),
        ),
        (
            SocketRef::new(fill, fill::PAINT.index()),
            SocketRef::new(object, path_object::PAINTS.index()),
        ),
        (
            SocketRef::new(object, path_object::LAYER.index()),
            SocketRef::new(output, 0),
        ),
    ];
    for (from, to) in links {
        inside.link(from, to).unwrap();
    }
    let user = graph.use_group(group).unwrap();
    graph
        .link(
            SocketRef::new(user, 0),
            SocketRef::new(stack, merge::LAYERS.index()),
        )
        .unwrap();
    // The square of the page alone.
    assert_eq!(
        drawn(&programs(&mut Evaluator::new(), &with(&doc, graph))).len(),
        1
    );
}

#[test]
fn a_link_made_or_removed_inside_a_group_evaluates_again() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (group, inner) = fill_group(&mut graph);
    painted_by(&mut graph, (object, paint), group, RED);
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(RED, 1.0)]
    );
    // Unlinked, the fill inside paints its own color.
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (input, _) = ends(inside);
    let color = SocketRef::new(inner, fill::COLOR.index());
    inside.unlink(inside.links_into(color)[0]).unwrap();
    inside
        .set_input(inner, fill::COLOR.index(), Value::Color(GREEN))
        .unwrap();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(GREEN, 1.0)]
    );
    let inside = &mut graph.group_mut(group).unwrap().graph;
    inside.link(SocketRef::new(input, 0), color).unwrap();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(RED, 1.0)]
    );
}

#[test]
fn a_use_removed_takes_its_scope_with_it() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (group, _) = fill_group(&mut graph);
    let (user, _) = painted_by(&mut graph, (object, paint), group, RED);
    let mut evaluator = Evaluator::new();
    programs(&mut evaluator, &with(&doc, graph.clone()));
    assert_eq!(evaluator.scopes.len(), 1);
    graph.remove(user).unwrap();
    assert_eq!(drawn(&programs(&mut evaluator, &with(&doc, graph))), []);
    assert!(evaluator.scopes.is_empty());
}

#[test]
fn a_muted_use_gives_its_input_of_each_output_s_type() {
    let (doc, _, _, paint) = square();
    let mut graph = doc.graph().clone();
    // A color in, a color out: its own green, whatever enters.
    let interface = Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![socket("Color", SocketType::Color)],
    };
    let group = graph.add_group("Green", interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (_, output) = ends(inside);
    let green = color_node(inside, GREEN);
    inside
        .link(SocketRef::new(green, 0), SocketRef::new(output, 0))
        .unwrap();
    let source = color_node(&mut graph, RED);
    let user = graph.use_group(group).unwrap();
    graph
        .link(SocketRef::new(source, 0), SocketRef::new(user, 0))
        .unwrap();
    graph
        .link(
            SocketRef::new(user, 0),
            SocketRef::new(paint, fill::COLOR.index()),
        )
        .unwrap();
    let mut evaluator = Evaluator::new();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph.clone()))),
        [(GREEN, 1.0)]
    );
    graph.set_muted(user, true).unwrap();
    assert_eq!(
        drawn(&programs(&mut evaluator, &with(&doc, graph))),
        [(RED, 1.0)]
    );
}

#[test]
fn a_scope_forgets_what_no_output_holds_any_more() {
    let (doc, stack, object, _) = square();
    let mut graph = doc.graph().clone();
    // Three copies of the square's layer, made inside a group.
    let interface = Interface {
        inputs: vec![socket("Layer", SocketType::Layer)],
        outputs: vec![socket("Copies", SocketType::Layer)],
    };
    let group = graph.add_group("Copies", interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (input, output) = ends(inside);
    let copies = inside.add(KindRef::Static(array::KIND), "Array");
    inside
        .link(
            SocketRef::new(input, 0),
            SocketRef::new(copies, array::LAYER.index()),
        )
        .unwrap();
    inside
        .link(
            SocketRef::new(copies, array::RESULT.index()),
            SocketRef::new(output, 0),
        )
        .unwrap();
    let user = graph.use_group(group).unwrap();
    graph
        .link(
            SocketRef::new(object, path_object::LAYER.index()),
            SocketRef::new(user, 0),
        )
        .unwrap();
    graph
        .link(
            SocketRef::new(user, 0),
            SocketRef::new(stack, merge::LAYERS.index()),
        )
        .unwrap();
    let mut evaluator = Evaluator::new();
    // Each move of the square places its copies anew.
    for step in 0..200 {
        let location = Vector::new(f64::from(step), 0.0);
        graph
            .set_input(
                object,
                path_object::LOCATION.index(),
                Value::Vector(location),
            )
            .unwrap();
        let drawn = drawn(evaluator.programs(&with(&doc, graph.clone())));
        // The square, and its copies but the first, which is the square itself.
        assert_eq!(drawn.len(), 3);
    }
    let scope = evaluator.scopes.values().next().unwrap();
    let placed = scope.evaluator.placed.outlines.entries.len();
    assert!(placed < 3 * 50, "{placed} placements kept");
}

/// Moves `node` into a group of its own, each of its linked sockets going through the group's
/// interface, as grouping it does: the use, which takes its place.
fn group_one(graph: &mut Graph, node: NodeId) -> NodeId {
    let original = graph.node(node).unwrap().clone();
    let kind = original.kind().clone();
    let mut links: Vec<Link> = graph
        .links()
        .filter(|link| link.to.node == node || link.from.node == node)
        .copied()
        .collect();
    links.sort_by_key(|link| link.id);
    let sockets = |is_input: bool| {
        let mut sockets: Vec<usize> = links
            .iter()
            .filter(|link| (if is_input { link.to } else { link.from }).node == node)
            .map(|link| {
                if is_input {
                    link.to.index
                } else {
                    link.from.index
                }
            })
            .collect();
        sockets.sort_unstable();
        sockets.dedup();
        sockets
    };
    let (inputs, outputs) = (sockets(true), sockets(false));
    let interface = Interface {
        inputs: (inputs.iter())
            .map(|&index| socket("In", kind.input(index).unwrap().0))
            .collect(),
        outputs: (outputs.iter())
            .map(|&index| socket("Out", kind.output(index).unwrap()))
            .collect(),
    };
    // Where each link out lies in its input's list, with its Merge entry.
    let placed: Vec<(Link, usize, Option<MergeEntry>)> = (links.iter())
        .filter(|link| link.from.node == node)
        .map(|link| {
            let position = graph.position_of(link.id).unwrap();
            (*link, position, graph.merge_entry(link.id))
        })
        .collect();
    let group = graph.add_group("One", interface);
    let inside = &mut graph.group_mut(group).unwrap().graph;
    let (input, output) = ends(inside);
    let copy = inside.add(kind.clone(), original.name.clone());
    for index in 0..kind.input_count() {
        inside
            .set_input(copy, index, original.input(index).unwrap().clone())
            .unwrap();
    }
    inside.node_mut(copy).unwrap().settings = original.settings.clone();
    for (at, &index) in inputs.iter().enumerate() {
        inside
            .link(SocketRef::new(input, at), SocketRef::new(copy, index))
            .unwrap();
    }
    for (at, &index) in outputs.iter().enumerate() {
        inside
            .link(SocketRef::new(copy, index), SocketRef::new(output, at))
            .unwrap();
    }
    graph.remove(node).unwrap();
    let user = graph.use_group(group).unwrap();
    for link in links.iter().filter(|link| link.to.node == node) {
        let at = inputs
            .iter()
            .position(|&index| index == link.to.index)
            .unwrap();
        graph.link(link.from, SocketRef::new(user, at)).unwrap();
    }
    let mut placed = placed;
    placed.sort_by_key(|(_, position, _)| *position);
    for (link, position, entry) in placed {
        let at = outputs
            .iter()
            .position(|&index| index == link.from.index)
            .unwrap();
        let made = graph
            .link_at(SocketRef::new(user, at), link.to, position)
            .unwrap();
        if let Some(entry) = entry
            && let Settings::Merge(entries) = &mut graph.node_mut(link.to.node).unwrap().settings
        {
            entries.insert(made.id, entry);
        }
    }
    user
}

#[test]
fn an_along_path_inside_a_group_gives_its_copies_to_the_object_outside() {
    let (mut doc, stack, object, _) = square();
    let motif = add_shape(&mut doc, stack, Shape::Rectangle(Vector::new(1.0, 1.0))).unwrap();
    let copies = crate::ops::add_modifier(&mut doc, object, along_path::KIND).unwrap();
    crate::ops::set_copied(&mut doc, copies, Some(motif)).unwrap();
    let mut graph = doc.graph().clone();
    graph
        .set_input(copies, along_path::COUNT.index(), Value::Int(4))
        .unwrap();
    let direct = programs(&mut Evaluator::new(), &with(&doc, graph.clone()));
    let objects = |programs: &[Arc<Program>]| -> Vec<Option<NodeId>> {
        programs
            .iter()
            .flat_map(|program| program.steps())
            .filter_map(|step| match step {
                Step::Draw(draw) => Some(draw.object),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        objects(&direct)
            .iter()
            .filter(|&&owner| owner == Some(object))
            .count(),
        1 + 4
    );
    group_one(&mut graph, copies);
    assert_eq!(programs(&mut Evaluator::new(), &with(&doc, graph)), direct);
}
