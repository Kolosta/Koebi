//! Where a use finds its group (ADR 0036): in the innermost graph defining its id among its
//! own graph and the graphs defining it, wherever the graph is evaluated from, as edits and
//! files find it.

use std::sync::Arc;

use super::{RED, drawn, ends, fill_group, painted_by, programs, socket, square, with};
use crate::eval::Evaluator;
use crate::graph::{Graph, GroupId, Interface, KindRef, SocketRef};
use crate::kinds::fill;
use crate::value::{SocketType, Value};

/// A color in, a paint out.
fn painting() -> Interface {
    Interface {
        inputs: vec![socket("Color", SocketType::Color)],
        outputs: vec![socket("Paint", SocketType::Paint)],
    }
}

/// Links the Group Input of a group's `graph` through a use of `group` into its Group Output:
/// the use.
fn through(graph: &mut Graph, group: GroupId, interface: Arc<Interface>) -> crate::NodeId {
    let (input, output) = ends(graph);
    let user = graph.add(KindRef::Group { group, interface }, "Use");
    graph
        .link(SocketRef::new(input, 0), SocketRef::new(user, 0))
        .unwrap();
    graph
        .link(SocketRef::new(user, 0), SocketRef::new(output, 0))
        .unwrap();
    user
}

#[test]
fn a_use_finds_its_group_where_its_graph_is_defined() {
    let (doc, _, object, paint) = square();
    let mut graph = doc.graph().clone();
    let (tinted, fill) = fill_group(&mut graph);
    let tinted_interface = Arc::clone(&graph.group(tinted).unwrap().interface);
    // `middle`, defined in the top graph, uses the top graph's `tinted`.
    let middle = graph.add_group("Middle", painting());
    let middle_interface = Arc::clone(&graph.group(middle).unwrap().interface);
    let inside = &mut graph.group_mut(middle).unwrap().graph;
    through(inside, tinted, Arc::clone(&tinted_interface));
    // `outer` defines a group of `tinted`'s id of its own, a quarter opaque, as only a file
    // can, and uses `middle`.
    let mut shadow = graph.group(tinted).unwrap().clone();
    shadow
        .graph
        .set_input(fill, fill::OPACITY.index(), Value::Float(0.25))
        .unwrap();
    let outer = graph.add_group("Outer", painting());
    let inside = &mut graph.group_mut(outer).unwrap().graph;
    assert!(inside.restore_group(tinted, shadow));
    let user = through(inside, middle, middle_interface);
    painted_by(&mut graph, (object, paint), outer, RED);
    // Evaluated inside `outer`, `middle` still finds the top graph's `tinted`.
    assert_eq!(
        drawn(&programs(&mut Evaluator::new(), &with(&doc, graph.clone()))),
        [(RED, 1.0)]
    );
    // A use in `outer`'s own graph finds `outer`'s.
    let inside = &mut graph.group_mut(outer).unwrap().graph;
    inside.remove(user).unwrap();
    through(inside, tinted, tinted_interface);
    assert_eq!(
        drawn(&programs(&mut Evaluator::new(), &with(&doc, graph))),
        [(RED, 0.25)]
    );
}
