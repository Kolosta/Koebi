//! References to objects (ADR 0042): what an object input may refer to, and setting it.
//!
//! - **What it may refer to:** an object of the document's top graph, neither the node holding
//!   the input nor an object fed by what enters it: a reference is an edge from every output of
//!   its object to the input, and such a one would close a cycle ([`Graph::reached_from`]). Nor
//!   an object lying in one whose place what enters it feeds: a group's member lies in the
//!   group's space, which no link shows.
//! - **Inside a node group,** an input refers to nothing: the group takes an object through its
//!   interface.

use super::{Document, Edit, GroupId, NodeId, OpError, SocketRef, graph_at, transaction};
use crate::graph::Graph;
use crate::kinds::path_data;
use crate::transforms::{self, placement};
use crate::value::{SocketType, Value};

/// Whether input `input` of the top graph `graph`, an object input, may refer to `object`.
#[must_use]
pub fn may_refer(graph: &Graph, input: SocketRef, object: NodeId) -> bool {
    is_object_input(graph, input) && !closes_cycle(graph, input, object, &graph.reached_from(input))
}

/// The objects input `input` of the top graph may refer to ([`may_refer`]), in id order: what
/// its field lists. Empty for what is no object input.
#[must_use]
pub fn referable(doc: &Document, input: SocketRef) -> Vec<NodeId> {
    let graph = doc.graph();
    if !is_object_input(graph, input) {
        return Vec::new();
    }
    let reached = graph.reached_from(input);
    graph
        .nodes()
        .map(crate::Node::id)
        .filter(|&object| !closes_cycle(graph, input, object, &reached))
        .collect()
}

/// Makes input `index` of `node`, a node of the graph at `at`, refer to `object`, or to nothing,
/// as one step named *Set Object*. Setting what it already refers to changes nothing.
///
/// # Errors
///
/// When a group of the address is missing, `node` does not exist ([`OpError::NoNode`]), the
/// input is no object input or `object` is no object of the top graph ([`OpError::WrongKind`]),
/// the node lies inside a node group ([`OpError::Customized`]), or the reference would close a
/// cycle ([`OpError::Cycle`]); nothing changes then.
pub fn refer(
    doc: &mut Document,
    at: &[GroupId],
    node: NodeId,
    index: usize,
    object: Option<NodeId>,
) -> Result<(), OpError> {
    let graph = graph_at(doc, at)?;
    let input = SocketRef::new(node, index);
    let held = graph.node(node).ok_or(OpError::NoNode(node))?;
    if !is_object_input(graph, input) {
        return Err(OpError::WrongKind(node));
    }
    if held.input(index) == Some(&Value::Object(object)) {
        return Ok(());
    }
    if let Some(object) = object {
        if !at.is_empty() {
            return Err(OpError::Customized("a node group holds no reference"));
        }
        if placement(graph, object).is_none() {
            return Err(OpError::WrongKind(object));
        }
        if closes_cycle(graph, input, object, &graph.reached_from(input)) {
            return Err(OpError::Cycle);
        }
    }
    transaction(doc, "Set Object", |doc| {
        let set = Edit::SetInput {
            node,
            index,
            value: Value::Object(object),
        };
        Ok(doc.apply(Edit::within(at, set))?)
    })
}

/// Whether `input` is a single object input of a node of `graph`.
fn is_object_input(graph: &Graph, input: SocketRef) -> bool {
    graph
        .node(input.node)
        .and_then(|node| node.kind().input(input.index))
        == Some((SocketType::Object, false))
}

/// Whether `input` referring to `object` would close a cycle, or refer to what is no object,
/// `reached` being what enters it reaches ([`Graph::reached_from`]).
fn closes_cycle(
    graph: &Graph,
    input: SocketRef,
    object: NodeId,
    reached: &std::collections::BTreeSet<(NodeId, usize)>,
) -> bool {
    let Some(node) = graph.node(object) else {
        return true;
    };
    placement(graph, object).is_none()
        || object == input.node
        || (0..node.kind().output_count()).any(|output| reached.contains(&(object, output)))
        || (graph.placing_holders(object).into_iter()).any(|holder| {
            placement(graph, holder)
                .is_some_and(|sockets| reached.contains(&(holder, sockets.world)))
        })
}

/// Whether path node `node`'s points stand for another object's (ADR 0042): its Object input
/// refers to one, or a valid link enters it. Its own points are kept, unused.
pub(super) fn reads_another(graph: &Graph, node: NodeId) -> bool {
    let input = SocketRef::new(node, path_data::OBJECT.index());
    graph.reference(input).is_some() || transforms::is_driven(graph, input)
}
