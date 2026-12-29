//! Instances and what they show: an instance's source ([`source_of`], [`set_source`]), the
//! instances showing an object ([`instances_of`]), the parts of its placement an instance
//! copies of its source's ([`copies`]), and an instance made an object of its own
//! ([`make_single`]).
//!
//! - **Copied**, an instance's location, rotation or scale is its source's as it resolves: a
//!   valid link from the source's own (its pass-through output) into the instance's. No longer
//!   copied, or made single, the part keeps the value it took, and the object stays where it
//!   lies.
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

use super::copies::{
    comes_along, copy_of, draws, ids_in_order, incoming, instance_input, is_path, refer_among,
    upstream,
};
use super::set_input;
use super::{
    Document, Edit, LinkId, MergeEntry, NodeId, OpError, SocketRef, edit_collection,
    instance_object, is_kind, link_as, path_object, placement, transaction,
};
use crate::collection::CollectionId;
use crate::edit::PlacedLink;
use crate::graph::{Graph, KindRef, Link, LinkStatus, Node};
use crate::transforms;
use crate::value::{SocketValue, Value};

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

/// The parts of its placement an instance copies of its source's ([`set_copies`]): each
/// linked from the source's own, as it resolves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Copies {
    /// Its location is its source's.
    pub location: bool,
    /// Its rotation is its source's.
    pub rotation: bool,
    /// Its scale is its source's.
    pub scale: bool,
}

/// The parts of its placement `instance` copies of its source's: those a valid link from the
/// source's own drives. None for what is no instance of an object.
pub fn copies(doc: &Document, instance: NodeId) -> Copies {
    let graph = doc.graph();
    let statuses = graph.statuses();
    let linked = |(input, from): (usize, SocketRef)| {
        let into = graph.links_into(SocketRef::new(instance, input));
        into.iter().any(|id| {
            matches!(statuses.get(id), Some(LinkStatus::Valid(_)))
                && graph.link_of(*id).is_some_and(|link| link.from == from)
        })
    };
    match source_of(doc, instance).and_then(|source| copied_from(graph, instance, source)) {
        Some([location, rotation, scale]) => Copies {
            location: linked(location),
            rotation: linked(rotation),
            scale: linked(scale),
        },
        None => Copies::default(),
    }
}

/// Sets the parts of its placement `instance` copies of its source's, as one step. A part
/// copied now is linked from the source's own, in place of what drove it; one no longer
/// copied is unlinked and keeps the value it took, so that the instance stays where it lies.
/// A link from the source kept invalid in a loop copies nothing: it is left as it is.
///
/// # Errors
///
/// When `instance` is no instance of an object, when a part copied now would close a loop
/// (nothing then changes), or when an edit fails.
pub fn set_copies(doc: &mut Document, instance: NodeId, copies: Copies) -> Result<(), OpError> {
    let graph = doc.graph();
    if !is_kind(graph, instance, instance_object::KIND.id) {
        return Err(OpError::WrongKind(instance));
    }
    let parts = source_of(doc, instance)
        .and_then(|source| copied_from(graph, instance, source))
        .ok_or(OpError::Customized("the instance shows no object"))?;
    let local = transforms::local(graph, instance).ok_or(OpError::WrongKind(instance))?;
    let values = [
        local.location.into_value(),
        local.rotation.into_value(),
        local.scale.into_value(),
    ];
    let was = self::copies(doc, instance);
    let changes = [
        (copies.location, was.location),
        (copies.rotation, was.rotation),
        (copies.scale, was.scale),
    ];
    transaction(doc, "Copy Placement", |doc| {
        for (((input, from), value), (on, was)) in parts.into_iter().zip(values).zip(changes) {
            let to = SocketRef::new(instance, input);
            if on && !was {
                let link = doc.link(from, to)?;
                if !matches!(
                    doc.graph().statuses().get(&link),
                    Some(LinkStatus::Valid(_))
                ) {
                    return Err(OpError::Customized("copying would close a loop"));
                }
            } else if was && !on {
                for id in doc.graph().links_into(to).to_vec() {
                    doc.apply(Edit::Unlink(id))?;
                }
                set_input(doc, instance, input, value)?;
            }
        }
        Ok(())
    })
}

/// The inputs of the parts `instance` copies of its source's, each with the value it takes.
fn copied_values(doc: &Document, instance: NodeId) -> Vec<(usize, Value)> {
    let graph = doc.graph();
    let copies = copies(doc, instance);
    let (Some(local), Some(sockets)) = (
        transforms::local(graph, instance),
        placement(graph, instance),
    ) else {
        return Vec::new();
    };
    [
        (
            copies.location,
            sockets.location,
            local.location.into_value(),
        ),
        (
            copies.rotation,
            sockets.rotation,
            local.rotation.into_value(),
        ),
        (copies.scale, sockets.scale, local.scale.into_value()),
    ]
    .into_iter()
    .filter(|&(copied, _, _)| copied)
    .map(|(_, input, value)| (input, value))
    .collect()
}

/// The location, rotation and scale inputs of `instance`, each with the output of `source`
/// it copies it from: the source's own, passed through.
pub(super) fn copied_from(
    graph: &Graph,
    instance: NodeId,
    source: NodeId,
) -> Option<[(usize, SocketRef); 3]> {
    let (to, from) = (placement(graph, instance)?, placement(graph, source)?);
    let KindRef::Static(kind) = graph.node(source)?.kind() else {
        return None;
    };
    let output = |input: usize| {
        let passed = kind.pass_through_of(input)?;
        Some(SocketRef::new(source, passed))
    };
    Some([
        (to.location, output(from.location)?),
        (to.rotation, output(from.rotation)?),
        (to.scale, output(from.scale)?),
    ])
}

/// Whether `instance` can be made an object of its own ([`make_single`]): an instance showing
/// a path object's local layer.
pub fn can_make_single(doc: &Document, instance: NodeId) -> bool {
    single_source(doc.graph(), instance).is_some()
}

/// Makes instance `instance` show path object `source`, as a linked duplicate of it does: its
/// local layer. What the instance copied of its former source's placement ([`copies`]) it
/// copies of the new one's. One undo step; nothing for the source it shows already.
///
/// # Errors
///
/// When `instance` is no instance, `source` is no path object, `source` draws from the
/// instance or copying a part of its placement would close a loop (its part comes from the
/// instance's, [`OpError::Cycle`]: [`super::sources`] lists those that may stand), or an edit
/// fails.
pub fn set_source(doc: &mut Document, instance: NodeId, source: NodeId) -> Result<(), OpError> {
    let graph = doc.graph();
    if !is_kind(graph, instance, instance_object::KIND.id) {
        return Err(OpError::WrongKind(instance));
    }
    if !is_path(graph, source) {
        return Err(OpError::WrongKind(source));
    }
    let input = SocketRef::new(instance, instance_object::SOURCE.index());
    let from = SocketRef::new(source, path_object::LOCAL_LAYER.index());
    if source_link(graph, instance).is_some_and(|link| link.from == from) {
        return Ok(());
    }
    let copied = copies(doc, instance);
    transaction(doc, "Set Source", |doc| {
        // Its parts copied of the former source keep the values they took meanwhile.
        if copied != Copies::default() {
            set_copies(doc, instance, Copies::default())?;
        }
        for id in doc.graph().links_into(input).to_vec() {
            doc.apply(Edit::Unlink(id))?;
        }
        let link = doc.link(from, input)?;
        if !matches!(doc.graph().status(link), Some(LinkStatus::Valid(_))) {
            return Err(OpError::Cycle);
        }
        if copied != Copies::default() {
            // Copying the new source's parts would close a loop: its part comes from the
            // instance's.
            set_copies(doc, instance, copied).map_err(|error| match error {
                OpError::Customized(_) => OpError::Cycle,
                error => error,
            })?;
        }
        Ok(())
    })
}

/// Makes instance `instance` an object of its own (Make Single): the path object it showed,
/// drawing its own copy of its source's geometry and paints, what it clips and its masks, the
/// objects there entering their originals' collections. It stays the object it was: its
/// id, its name, its place, its links (its stack and its entry there, its parent, its
/// children), so its collections and the selection. What it copied of its source's placement
/// ([`copies`]) keeps the value it took. What the copies take of other nodes they still take
/// of them; what they took of the instance, they take of the same output of it.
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
    // What it copied of its source keeps the value it took, as the path object's own.
    let copied: Vec<(usize, Value)> = copied_values(doc, instance)
        .into_iter()
        .map(|(input, value)| (path_input(input), value))
        .collect();
    let copying = |link: &Link| {
        link.to.node == instance
            && copied
                .iter()
                .any(|&(input, _)| path_input(link.to.index) == input)
    };
    // Its links as the path object's, but the one from its source and those copying it.
    let mut links: Vec<PlacedLink> = graph
        .links_of(instance)
        .filter(|link| link.to != SocketRef::new(instance, instance_object::SOURCE.index()))
        .filter(|link| !copying(link))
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
    // What refers to the instance refers to the path object in its place.
    let references = graph.referrers(instance).collect();
    transaction(doc, "Make Single", |doc| {
        doc.apply(Edit::RemoveNode(instance))?;
        doc.apply(Edit::RestoreNode {
            node: Box::new(single),
            links,
            references,
        })?;
        for (input, value) in copied {
            set_input(doc, instance, input, value)?;
        }
        let mut copies = BTreeMap::from([(source, instance)]);
        let made: Vec<Node> = (nodes.iter())
            .map(|node| {
                let copy = doc.graph_mut().copy_node(node);
                copies.insert(node.id(), copy.id());
                copy
            })
            .collect();
        // A reference among them follows its object's copy (ADR 0042).
        for copy in made {
            let copy = refer_among(copy, &copies, Some(doc.graph()));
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

/// The output of an instance that gives what output `index` of a path object gives, when it
/// is a part of its placement passed through: the inverse of [`path_output`].
pub(super) fn instance_output(index: usize) -> Option<usize> {
    path_object::KIND
        .passed_through(index)
        .filter(|&input| input >= path_object::LOCATION.index())
        .and_then(|input| instance_object::KIND.pass_through_of(instance_input(input)))
}

/// The output of a path object that gives what output `index` of an instance gives: its layer,
/// its world transform, a part of its placement passed through.
fn path_output(index: usize) -> usize {
    if index == instance_object::WORLD.index() {
        return path_object::WORLD.index();
    }
    instance_object::KIND
        .passed_through(index)
        .filter(|&input| input >= instance_object::LOCATION.index())
        .and_then(|input| path_object::KIND.pass_through_of(path_input(input)))
        .unwrap_or(path_object::LAYER.index())
}
