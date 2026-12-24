//! Instances and what they show: an instance's source ([`source_of`]), the instances showing
//! an object ([`instances_of`]), and an instance made an object of its own ([`make_single`]).
//!
//! - **Made single**, an instance becomes the path object it showed, drawing its own copy of
//!   its source's geometry and paints, what it clips and its masks (those objects copied too,
//!   in their originals' collections, as [`super::copies`] copies them), and stays the object it
//!   was: its id, its name, its place, its links (its stack and its entry there, its parent, its
//!   children), so its collections and the selection. What the copies take of other nodes (a
//!   color two paints share, a motif, another object's geometry driving it) they still take of
//!   them; what they took of the instance, they take of the same output of it.
//! - **Only as it is shown:** an instance showing its source's local layer, as a linked
//!   duplicate does. One rewired to show another output would draw otherwise once single.
//! - **Links keep their order**, as copies' do ([`super::copies`]): the copies' links get ids in
//!   the order of the originals', so that of links closing a cycle, the copy's invalid one is
//!   the original's.

use std::collections::BTreeMap;

use super::copies::{comes_along, copy_of, draws, ids_in_order, incoming, is_path, upstream};
use super::{
    Document, Edit, LinkId, MergeEntry, NodeId, OpError, SocketRef, edit_collection,
    instance_object, is_kind, link_as, path_object, placement, transaction,
};
use crate::collection::CollectionId;
use crate::edit::PlacedLink;
use crate::graph::{Graph, Link, Node};

/// The object instance `instance` shows, its source; `None` when it is no instance or shows no
/// object.
pub fn source_of(doc: &Document, instance: NodeId) -> Option<NodeId> {
    let link = source_link(doc.graph(), instance)?;
    placement(doc.graph(), link.from.node).map(|_| link.from.node)
}

/// The instances that show `source`, in the order of their ids.
pub fn instances_of(doc: &Document, source: NodeId) -> Vec<NodeId> {
    let graph = doc.graph();
    let mut instances: Vec<NodeId> = graph
        .links_of(source)
        .filter(|link| {
            link.from.node == source
                && link.to.index == instance_object::SOURCE.index()
                && is_kind(graph, link.to.node, instance_object::KIND.id)
        })
        .map(|link| link.to.node)
        .collect();
    instances.sort_unstable();
    instances.dedup();
    instances
}

/// Whether `instance` can be made an object of its own ([`make_single`]): an instance showing
/// a path object's local layer.
pub fn can_make_single(doc: &Document, instance: NodeId) -> bool {
    single_source(doc.graph(), instance).is_some()
}

/// Makes instance `instance` an object of its own (Make Single): the path object it showed,
/// drawing its own copy of its source's geometry and paints, what it clips and its masks, the
/// objects there entering their originals' collections. It stays the object it was: its
/// id, its name, its place, its links (its stack and its entry there, its parent, its
/// children), so its collections and the selection. What the copies take of other nodes they
/// still take of them; what they took of the instance, they take of the same output of it.
///
/// # Errors
///
/// When `instance` is no instance or does not show a path object's local layer, or an edit
/// fails.
pub fn make_single(doc: &mut Document, instance: NodeId) -> Result<(), OpError> {
    let graph = doc.graph();
    let node = graph.node(instance).ok_or(OpError::NoNode(instance))?;
    if !is_kind(graph, instance, instance_object::KIND.id) {
        return Err(OpError::WrongKind(instance));
    }
    let source = single_source(graph, instance).ok_or(OpError::Customized(
        "the instance does not show a path object's local layer",
    ))?;
    let shared = instance_object::LOCATION.index()..=instance_object::VISIBLE.index();
    let single = node.as_kind(
        path_object::KIND,
        shared.map(|index| (index, path_input(index))),
    );
    // Its links as the path object's, but the one from its source.
    let mut links: Vec<PlacedLink> = graph
        .links_of(instance)
        .filter(|link| link.to != SocketRef::new(instance, instance_object::SOURCE.index()))
        .map(|link| {
            let mut placed = *link;
            if placed.to.node == instance {
                placed.to.index = path_input(placed.to.index);
            }
            if placed.from.node == instance {
                placed.from.index = path_output(placed.from.index);
            }
            PlacedLink {
                link: placed,
                position: graph.position_of(link.id).unwrap_or(0),
                entry: graph.merge_entry(link.id),
            }
        })
        .collect();
    links.sort_by_key(|placed| placed.link.id);
    links.dedup_by_key(|placed| placed.link.id);
    links.sort_by_key(|placed| placed.position);
    // What draws the source, the objects it clips and its masks with all that draws them, and
    // the links into it, input after input, each input's in order.
    // An object driving the source's geometry stays the one it drives, and the instance is
    // not its own source's.
    let drawing = upstream(graph, &[source], |link| {
        if link.from.node == instance {
            false
        } else if link.to.node == source {
            draws(graph, link.to)
                && placement(graph, link.from.node).is_none_or(|from| from.layer == link.from.index)
        } else {
            comes_along(graph, link)
        }
    });
    let nodes: Vec<Node> = drawing
        .iter()
        .filter(|&&id| id != source)
        .filter_map(|&id| graph.node(id).cloned())
        .collect();
    let mut members: BTreeMap<CollectionId, Vec<NodeId>> = BTreeMap::new();
    for node in &nodes {
        for collection in doc.collections().of(node.id()) {
            members.entry(collection.id).or_default().push(node.id());
        }
    }
    let into: Vec<(Link, Option<MergeEntry>)> = drawing
        .iter()
        .flat_map(|&id| incoming(graph, id))
        .filter(|link| link.to.node != source || draws(graph, link.to))
        .map(|link| (*link, graph.merge_entry(link.id)))
        .collect();
    transaction(doc, "Make Single", |doc| {
        doc.apply(Edit::RemoveNode(instance))?;
        doc.apply(Edit::RestoreNode {
            node: Box::new(single),
            links,
        })?;
        let mut copies = BTreeMap::from([(source, instance)]);
        for node in &nodes {
            let copy = doc.graph_mut().copy_node(node);
            copies.insert(node.id(), copy.id());
            doc.apply(Edit::AddNode(Box::new(copy)))?;
        }
        // Ids given in the originals' order; then links made in each input's.
        let originals: Vec<LinkId> = into.iter().map(|(link, _)| link.id).collect();
        let ids = ids_in_order(doc, &originals);
        for ((link, entry), id) in into.iter().zip(ids) {
            let to = SocketRef::new(copy_of(&copies, link.to.node)?, link.to.index);
            let from = if link.from.node == instance {
                SocketRef::new(instance, path_output(link.from.index))
            } else {
                copies
                    .get(&link.from.node)
                    .map_or(link.from, |&copy| SocketRef::new(copy, link.from.index))
            };
            link_as(doc, id, from, to, None, *entry)?;
        }
        // The objects copied enter the collections their originals are in.
        for (collection, objects) in &members {
            let copied = objects
                .iter()
                .map(|&object| copy_of(&copies, object))
                .collect::<Result<Vec<_>, _>>()?;
            edit_collection(doc, *collection, |c| c.members.extend(copied))?;
        }
        Ok(())
    })
}

/// The link into `instance`'s source input, when it is an instance showing something.
fn source_link(graph: &Graph, instance: NodeId) -> Option<&Link> {
    if !is_kind(graph, instance, instance_object::KIND.id) {
        return None;
    }
    let source = SocketRef::new(instance, instance_object::SOURCE.index());
    graph.link_of(*graph.links_into(source).first()?)
}

/// The path object `instance` shows through its local layer, as [`make_single`] needs it.
fn single_source(graph: &Graph, instance: NodeId) -> Option<NodeId> {
    let link = source_link(graph, instance)?;
    let local = link.from.index == path_object::LOCAL_LAYER.index();
    (local && is_path(graph, link.from.node)).then_some(link.from.node)
}

/// The input of a path object that is input `index` of an instance: both have the same ones
/// after their own.
const fn path_input(index: usize) -> usize {
    index - instance_object::LOCATION.index() + path_object::LOCATION.index()
}

/// The output of a path object that gives what output `index` of an instance gives: its layer,
/// its world transform.
const fn path_output(index: usize) -> usize {
    if index == instance_object::WORLD.index() {
        path_object::WORLD.index()
    } else {
        path_object::LAYER.index()
    }
}
