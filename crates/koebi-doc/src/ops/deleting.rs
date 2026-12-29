//! Deleting objects and nodes: an object with what only it uses ([`delete`], the Viewport's and
//! the Outliner's X), or alone ([`remove_object`], the Node Graph's X), and the nodes up the
//! inputs of what goes that feed nothing else ([`take_upstream`]).
//!
//! What only a node uses is found up the links into it and the objects it refers to (ADR
//! 0042): a node whose outputs all feed what goes, and that only what goes refers to, goes
//! too, and so on up its own inputs. Objects on a page stay, whatever they feed: deleting what
//! they feed never deletes what the document shows elsewhere.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    ClearParent, CollectionId, Document, Edit, NodeId, OpError, SocketRef, clear_parent,
    edit_collection, masks, transaction,
};
use crate::graph::Graph;
use crate::transforms::{self, placement};

/// Deletes `object` (X, Delete), with what only it uses: its geometry chain, its paints and the
/// values that feed only them, and for a group its stack and every member, deleted the same
/// way. Its children stay where they are, their parent cleared (*Keep Transform*);
/// instances of it lose their source; it leaves its stacks and collections. Objects kept aside
/// in no page that only it uses go with it: the source of an instance pasted without its own.
///
/// # Errors
///
/// When `object` is not an object, or an edit fails.
pub fn delete(doc: &mut Document, object: NodeId) -> Result<(), OpError> {
    if placement(doc.graph(), object).is_none() {
        return Err(OpError::WrongKind(object));
    }
    transaction(doc, "Delete", |doc| {
        delete_within(doc, object, &mut Vec::new())
    })
}

/// Deletes `object` as [`delete`] says, within its transaction. `going` holds the objects whose
/// deletion is under way around it, which it never deletes again: objects that hold one another,
/// as links closing a cycle may make them (an object linked into its own clip stack, ADR 0028),
/// go once each (issue #424).
fn delete_within(
    doc: &mut Document,
    object: NodeId,
    going: &mut Vec<NodeId>,
) -> Result<(), OpError> {
    going.push(object);
    release_children(doc, object)?;
    // What it holds goes with it: a group's members, what an object clips, its masks, each
    // still held by it when its turn comes. They lie two links up its inputs (issue #422);
    // one that a member's deletion leaves held by it goes as well.
    for member in masks::two_up(doc.graph(), object) {
        if !going.contains(&member) && transforms::holder(doc.graph(), member) == Some(object) {
            delete_within(doc, member, going)?;
        }
    }
    // The object, and every node whose outputs only feed what goes: its own upstream. Objects
    // stay, but those kept aside in no page to feed others.
    let graph = doc.graph();
    let mut doomed = BTreeSet::from([object]);
    // Masking, its coverages go too; a clip stack it leaves empty goes after it.
    doomed.extend(coverages(graph, object));
    let left = transforms::stack_of(graph, object);
    take_upstream(graph, &mut doomed, vec![object], |source| {
        is_shown_object(graph, source)
    });
    forget(doc, &doomed)?;
    for node in doomed {
        doc.apply(Edit::RemoveNode(node))?;
    }
    going.pop();
    masks::drop_emptied(doc, left)
}

/// Removes `object` alone, within a transaction: the Node Graph's X. What fed it stays where it
/// is, unlinked from it, to be used again: its geometry, its paints, a group's stack and its
/// members. As [`delete`] does, its children stay where they are, their parent cleared;
/// instances of it lose their source; it leaves its stacks and collections, and a clip stack it
/// leaves empty goes. Its coverages among another object's masks go with it: they are how it
/// lies among them, as a link is how it lies in a stack.
pub(super) fn remove_object(doc: &mut Document, object: NodeId) -> Result<(), OpError> {
    release_children(doc, object)?;
    let graph = doc.graph();
    let left = transforms::stack_of(graph, object);
    let mut going = BTreeSet::from([object]);
    going.extend(coverages(graph, object));
    forget(doc, &going)?;
    for node in going {
        doc.apply(Edit::RemoveNode(node))?;
    }
    masks::drop_emptied(doc, left)
}

/// The Layer coverages of `object`'s layer that mask another object: how it lies among the
/// masks of each.
fn coverages(graph: &Graph, object: NodeId) -> impl Iterator<Item = NodeId> + '_ {
    let layer = placement(graph, object).map(|sockets| SocketRef::new(object, sockets.layer));
    let links = layer.into_iter().flat_map(|layer| graph.links_from(layer));
    links
        .map(|link| link.to.node)
        .filter(|&node| transforms::masked(graph, node).is_some())
}

/// Adds to `doomed` every node of `graph` whose outputs all feed what is doomed, and that only
/// what is doomed refers to, found up the links into the nodes of `from` and the objects they
/// refer to, then likewise from each node added: what only they use. A node that `stays` is
/// never added, and what lies up it is not reached through it. A node feeding two that go is
/// met again when the second goes.
pub(super) fn take_upstream(
    graph: &Graph,
    doomed: &mut BTreeSet<NodeId>,
    mut from: Vec<NodeId>,
    stays: impl Fn(NodeId) -> bool,
) {
    while let Some(node) = from.pop() {
        let linked = graph.links_of(node).filter(|link| link.to.node == node);
        let referred = graph.references_held(node).map(|(_, object)| object);
        let sources: Vec<NodeId> = linked.map(|link| link.from.node).chain(referred).collect();
        for source in sources {
            let feeds_what_goes = |doomed: &BTreeSet<NodeId>| {
                let consumers = graph
                    .links_of(source)
                    .filter(|link| link.from.node == source);
                consumers
                    .map(|link| link.to.node)
                    .chain(graph.referrers(source).map(|input| input.node))
                    .all(|to| doomed.contains(&to))
            };
            if !doomed.contains(&source) && !stays(source) && feeds_what_goes(doomed) {
                doomed.insert(source);
                from.push(source);
            }
        }
    }
}

/// Whether `node` is an object on a page, which deleting what it feeds never deletes.
pub(super) fn is_shown_object(graph: &Graph, node: NodeId) -> bool {
    placement(graph, node).is_some() && transforms::page_of(graph, node).is_some()
}

/// Clears the parent of `object`'s children, which keep their place in the world.
fn release_children(doc: &mut Document, object: NodeId) -> Result<(), OpError> {
    for child in transforms::children(doc.graph(), object) {
        clear_parent(doc, child, ClearParent::KeepTransform)?;
    }
    Ok(())
}

/// Makes the collections holding nodes of `going` forget them, one edit for each collection.
pub(super) fn forget(doc: &mut Document, going: &BTreeSet<NodeId>) -> Result<(), OpError> {
    let mut forgotten: BTreeMap<CollectionId, Vec<NodeId>> = BTreeMap::new();
    for &node in going {
        for collection in doc.collections().of(node) {
            forgotten.entry(collection.id).or_default().push(node);
        }
    }
    for (collection, nodes) in forgotten {
        edit_collection(doc, collection, |c| {
            for node in &nodes {
                c.members.remove(node);
            }
        })?;
    }
    Ok(())
}
