//! What may stand in an object's row: the path objects a Boolean may combine its geometry with
//! ([`operands`]), an Along Path may copy ([`contents`]) and an instance may show ([`sources`]).
//!
//! - **No cycle:** an object is offered when the link that would set it is valid, its output
//!   out of what the input reaches ([`Graph::reached_from`]), so the operations take it. An
//!   object only related to the node otherwise (a child of the modified object, parented to
//!   it) is offered.
//! - **An instance's copies:** a source is offered when what the instance copies of its
//!   source's placement could be copied of it too ([`super::set_source`]).

use std::collections::BTreeSet;

use super::copies::is_path;
use super::instances::copied_from;
use super::{
    Document, NodeId, SocketRef, along_path, copies, instance_object, path_object, placement,
};
use crate::graph::Node;
use crate::kinds::boolean;

/// The path objects whose output `output` may feed input `to`, sorted by id: those whose link
/// there would be valid, the input not reaching that output.
#[must_use]
pub fn may_feed(doc: &Document, to: SocketRef, output: usize) -> Vec<NodeId> {
    let graph = doc.graph();
    let reached = graph.reached_from(to);
    (graph.nodes())
        .map(Node::id)
        .filter(|&id| is_path(graph, id) && !reached.contains(&(id, output)))
        .collect()
}

/// The path objects Boolean `modifier` may combine its geometry with ([`super::set_operand`]),
/// sorted by id.
#[must_use]
pub fn operands(doc: &Document, modifier: NodeId) -> Vec<NodeId> {
    let to = SocketRef::new(modifier, boolean::OPERAND.index());
    may_feed(doc, to, path_object::WORLD_GEOMETRY.index())
}

/// The path objects Along Path `modifier` may copy ([`super::set_copied`]), sorted by id.
#[must_use]
pub fn contents(doc: &Document, modifier: NodeId) -> Vec<NodeId> {
    let to = SocketRef::new(modifier, along_path::CONTENT.index());
    may_feed(doc, to, path_object::LOCAL_LAYER.index())
}

/// The path objects instance `instance` may show ([`super::set_source`]), sorted by id: what it
/// copies of its source's placement, it could copy of each.
#[must_use]
pub fn sources(doc: &Document, instance: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    let to = SocketRef::new(instance, instance_object::SOURCE.index());
    let mut found = may_feed(doc, to, path_object::LOCAL_LAYER.index());
    let copied = copies(doc, instance);
    let Some(parts) = placement(graph, instance) else {
        return found;
    };
    // What each part copied reaches: the source's part may not come from there.
    let reached = |is_copied: bool, input: usize| {
        is_copied.then(|| graph.reached_from(SocketRef::new(instance, input)))
    };
    let reached: [Option<BTreeSet<(NodeId, usize)>>; 3] = [
        reached(copied.location, parts.location),
        reached(copied.rotation, parts.rotation),
        reached(copied.scale, parts.scale),
    ];
    if reached.iter().all(Option::is_none) {
        return found;
    }
    found.retain(|&source| {
        copied_from(graph, instance, source).is_some_and(|from| {
            (from.iter().zip(&reached)).all(|((_, from), reached)| {
                reached
                    .as_ref()
                    .is_none_or(|reached| !reached.contains(&(from.node, from.index)))
            })
        })
    });
    found
}
