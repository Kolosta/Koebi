//! Grouping nodes ([`group_nodes`]): the nodes copied into a new group's graph with the links
//! among them, and a use of the group in their place, linked as they were. A reference a node
//! held (ADR 0042) is the use's: the group takes its object through an input of its own.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koebi_geom::Point;

use super::{
    Expected, Place, add_link, can_group, center, input_socket, output_socket, output_type,
    set_entry,
};
use crate::document::Document;
use crate::edit::Edit;
use crate::graph::{
    Graph, GroupId, GroupSocket, Interface, Invalid, KindRef, Link, LinkId, LinkStatus, MergeEntry,
    Node, NodeGroup, NodeId, SocketRef,
};
use crate::ops::{OpError, transaction};
use crate::value::{Conversion, Quantity, SocketType, Value};

/// How far a group's input and output stand from its nodes, in the Node Graph's units.
const END_GAP: f64 = 240.0;

/// A link with its place in its input's list and its Merge entry, as it was.
type Placed = (Link, usize, Option<MergeEntry>);

/// Turns the nodes of `nodes`, nodes of the graph at `at`, that can go into a group
/// ([`can_group`]) into a node group named `name`, used in their place, as one step (*Group
/// Nodes*). The others stay where they are. The group is one of the document's, which every
/// graph inside finds. The use is selected alone, and active, in the graph at `at`. Returns it.
///
/// # Errors
///
/// When a group of the address is missing ([`EditError::Group`](crate::EditError::Group)) or
/// the address leads inside a group defining groups of its own ([`OpError::NestedGroups`]),
/// when a node of
/// `nodes` is not in the graph ([`OpError::NoNode`]), when none can go into a group
/// ([`OpError::NothingToGroup`]), when the document would not draw the same
/// ([`OpError::Inexact`]: a cycle runs across the nodes' edge, or would run through the use, as
/// a use reads all of its inputs for each of its outputs; or an input reads a reference beside
/// a link that is not valid, which the link bringing the object in would replace), or when an
/// edit fails; nothing changes then.
pub fn group_nodes(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    name: &str,
) -> Result<NodeId, OpError> {
    let place = Place::of(doc, at)?;
    let graph = place.graph(doc)?;
    for &node in nodes {
        graph.node(node).ok_or(OpError::NoNode(node))?;
    }
    let grouped: BTreeSet<NodeId> = (nodes.iter().copied())
        .filter(|&node| can_group(graph, node))
        .collect();
    if grouped.is_empty() {
        return Err(OpError::NothingToGroup);
    }
    let crossing = Crossing::of(graph, &grouped);
    if crossing.is_on_cycle() {
        return Err(OpError::Inexact);
    }
    let interface = crossing.interface(graph);
    let center = center(
        grouped
            .iter()
            .filter_map(|&node| graph.node(node)?.position),
    );
    let mut expected = Expected::kept(graph, place, |node| grouped.contains(&node));
    transaction(doc, "Group Nodes", |doc| {
        let made = (name, interface);
        let (id, group) = made_group(doc, place, (&grouped, &crossing), made, &mut expected)?;
        let interface = Arc::clone(&group.interface);
        doc.apply(Edit::AddGroup {
            id,
            group: Box::new(group),
        })?;
        for &node in &grouped {
            place.apply(doc, Edit::RemoveNode(node))?;
        }
        let mut user = (place.graph_mut(doc)?).new_node(
            KindRef::Group {
                group: id,
                interface,
            },
            name,
        );
        user.position = center;
        let user_id = user.id();
        place.apply(doc, Edit::AddNode(Box::new(user)))?;
        for (index, source) in crossing.sources.iter().enumerate() {
            let made = place.graph_mut(doc)?.new_link_id();
            let to = SocketRef::new(user_id, index);
            add_link(doc, (place, made), (source.from, to), (usize::MAX, None))?;
            // The source's value enters the use as it is.
            let same = Some(LinkStatus::Valid(Conversion::Same));
            expected.add(place, made, same);
        }
        for (at, &(object, _)) in crossing.referred.iter().enumerate() {
            let set = Edit::SetInput {
                node: user_id,
                index: crossing.sources.len() + at,
                value: Value::Object(Some(object)),
            };
            place.apply(doc, set)?;
        }
        for &(link, position, entry) in &crossing.out_by_place() {
            let made = place.graph_mut(doc)?.new_link_id();
            let from = SocketRef::new(user_id, crossing.output_of(link.from)?);
            add_link(doc, (place, made), (from, link.to), (position, entry))?;
            let status = crossing.statuses.get(&link.id).copied().flatten();
            expected.add(place, made, status);
        }
        expected.check(doc)?;
        let mut selection = doc.selection().clone();
        selection.set_node_graph(at);
        selection.clear_nodes();
        selection.select_node(user_id);
        selection.set_active_node(Some(user_id));
        doc.select(selection, "Select");
        Ok(user_id)
    })
}

/// An output outside feeding grouped nodes: a group's input.
struct Source {
    /// The output.
    from: SocketRef,
    /// The first grouped input it feeds, in the order of the nodes, which names the group's
    /// input.
    first: SocketRef,
}

/// The links crossing the edge of a set of nodes to group, and the interface they make.
struct Crossing {
    /// The outputs outside feeding grouped nodes, each once, in the order of the nodes they
    /// feed: the group's inputs.
    sources: Vec<Source>,
    /// Each source's index among [`Self::sources`].
    source_index: BTreeMap<SocketRef, usize>,
    /// The objects grouped inputs refer to, each once, with the first input referring to it,
    /// in the order of the nodes: the group's inputs after the sources' (ADR 0042).
    referred: Vec<(NodeId, SocketRef)>,
    /// The grouped inputs reading a reference, with their object's index among
    /// [`Self::referred`].
    holders: Vec<(SocketRef, usize)>,
    /// The grouped outputs feeding nodes outside, each once, in the order of their nodes and
    /// indices: the group's outputs.
    ends: Vec<SocketRef>,
    /// Each end's index among [`Self::ends`].
    end_index: BTreeMap<SocketRef, usize>,
    /// The links from grouped outputs into nodes outside.
    out: Vec<Placed>,
    /// The status of each link crossing the edge, in and out.
    statuses: BTreeMap<LinkId, Option<LinkStatus>>,
}

impl Crossing {
    /// What crosses the edge of the `grouped` nodes of `graph`: their sources outside, in the
    /// order of the grouped nodes' ids and inputs, and their outputs feeding nodes outside.
    fn of(graph: &Graph, grouped: &BTreeSet<NodeId>) -> Self {
        let mut crossing = Self {
            sources: Vec::new(),
            source_index: BTreeMap::new(),
            referred: Vec::new(),
            holders: Vec::new(),
            ends: Vec::new(),
            end_index: BTreeMap::new(),
            out: Vec::new(),
            statuses: BTreeMap::new(),
        };
        for &node in grouped {
            let count = graph.node(node).map_or(0, |n| n.kind().input_count());
            for index in 0..count {
                let to = SocketRef::new(node, index);
                let is_driven = (graph.links_into(to).iter())
                    .any(|&id| matches!(graph.status(id), Some(LinkStatus::Valid(_))));
                // A reference no valid link hides: evaluation reads it.
                if !is_driven && let Some(object) = graph.reference(to) {
                    let at = (crossing.referred.iter())
                        .position(|&(referred, _)| referred == object)
                        .unwrap_or_else(|| {
                            crossing.referred.push((object, to));
                            crossing.referred.len() - 1
                        });
                    crossing.holders.push((to, at));
                }
                for link in graph.links_into(to) {
                    let Some(link) = graph.link_of(*link) else {
                        continue;
                    };
                    if grouped.contains(&link.from.node) {
                        continue;
                    }
                    crossing.statuses.insert(link.id, graph.status(link.id));
                    if !crossing.source_index.contains_key(&link.from) {
                        let at = crossing.sources.len();
                        crossing.source_index.insert(link.from, at);
                        crossing.sources.push(Source {
                            from: link.from,
                            first: to,
                        });
                    }
                }
            }
            let mut leaving: Vec<&Link> = graph
                .links_of(node)
                .filter(|link| link.from.node == node && !grouped.contains(&link.to.node))
                .collect();
            leaving.sort_by_key(|link| (link.from.index, link.id));
            for link in leaving {
                if !crossing.end_index.contains_key(&link.from) {
                    crossing.end_index.insert(link.from, crossing.ends.len());
                    crossing.ends.push(link.from);
                }
                crossing.statuses.insert(link.id, graph.status(link.id));
                let position = graph.position_of(link.id).unwrap_or(usize::MAX);
                crossing
                    .out
                    .push((*link, position, graph.merge_entry(link.id)));
            }
        }
        crossing
    }

    /// Whether a cycle runs across the edge: its invalid link, the newest, would not stay so
    /// once the use takes the nodes' place.
    fn is_on_cycle(&self) -> bool {
        self.statuses
            .values()
            .any(|status| *status == Some(LinkStatus::Invalid(Invalid::Cycle)))
    }

    /// The group's interface: an input for each source, of its type, named after the first
    /// grouped input it feeds, then one for each object referred to, named after the first input
    /// referring to it; an output for each end, of its type and name.
    fn interface(&self, graph: &Graph) -> Interface {
        let referred = self.referred.iter().map(|&(_, first)| {
            let (name, quantity) = graph.node(first.node).map_or_else(
                || (String::new(), Quantity::Scalar),
                |node| input_socket(node.kind(), first.index),
            );
            GroupSocket {
                name,
                ty: SocketType::Object,
                quantity,
            }
        });
        let inputs = (self.sources.iter())
            .map(|source| {
                let target = graph.node(source.first.node);
                let (name, quantity) = target.map_or_else(
                    || (String::new(), Quantity::Scalar),
                    |node| input_socket(node.kind(), source.first.index),
                );
                let ty = output_type(graph, source.from)
                    .filter(|ty| *ty != SocketType::Any)
                    .or_else(|| Some(target?.kind().input(source.first.index)?.0))
                    .unwrap_or(SocketType::Any);
                GroupSocket { name, ty, quantity }
            })
            .chain(referred)
            .collect();
        let outputs = (self.ends.iter())
            .map(|&from| {
                let (name, quantity) = graph.node(from.node).map_or_else(
                    || (String::new(), Quantity::Scalar),
                    |node| output_socket(node.kind(), from.index),
                );
                GroupSocket {
                    name,
                    ty: output_type(graph, from).unwrap_or(SocketType::Any),
                    quantity,
                }
            })
            .collect();
        Interface { inputs, outputs }
    }

    /// The links leaving the group, in the order of their places in their inputs' lists: put
    /// back in this order, each lands where it was.
    fn out_by_place(&self) -> Vec<Placed> {
        let mut out = self.out.clone();
        out.sort_by_key(|(link, position, _)| (*position, link.id));
        out
    }

    /// The group's output that grouped output `from` becomes.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] for an output that leaves no link: never for the links out.
    fn output_of(&self, from: SocketRef) -> Result<usize, OpError> {
        self.end_index.get(&from).copied().ok_or(OpError::Inexact)
    }
}

/// A link to make inside the group: where it goes, its place among its input's links, its
/// Merge entry, and the link it stands for with that one's status.
struct Inner {
    from: SocketRef,
    to: SocketRef,
    position: usize,
    entry: Option<MergeEntry>,
    original: LinkId,
    status: Option<LinkStatus>,
}

/// The node group the `grouped` nodes of the graph at `place` make, a group of the document:
/// copies of them with their links among themselves, linked from its Group Input and into its
/// Group Output as `crossing` says. What the links made inside must keep goes to `expected`.
fn made_group(
    doc: &mut Document,
    place: Place,
    (grouped, crossing): (&BTreeSet<NodeId>, &Crossing),
    (name, interface): (&str, Interface),
    expected: &mut Expected,
) -> Result<(GroupId, NodeGroup), OpError> {
    let graph = place.graph(doc)?;
    let originals: Vec<Node> = (grouped.iter())
        .filter_map(|&node| graph.node(node).cloned())
        .collect();
    let (id, mut group) = doc.graph_mut().new_group(name, interface);
    let inner = &mut group.graph;
    let ends = |is_input: bool| {
        inner
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(Node::id)
            .ok_or(OpError::Inexact)
    };
    let (input, output) = (ends(true)?, ends(false)?);
    let mut copies = BTreeMap::new();
    for node in &originals {
        let mut copy = inner.copy_node(node);
        // A group's graph holds no reference: what a copy reads enters by the group's input.
        for index in 0..copy.kind().input_count() {
            if matches!(copy.input(index), Some(Value::Object(Some(_)))) {
                copy = copy.with_held(index, Value::Object(None));
            }
        }
        copy.position = node.position;
        copies.insert(node.id(), copy.id());
        if !inner.insert_node(copy) {
            return Err(OpError::Inexact);
        }
    }
    let inside = |socket: SocketRef| {
        copies
            .get(&socket.node)
            .map(|&copy| SocketRef::new(copy, socket.index))
    };
    // The links into each grouped input, as they were: from a grouped node, or from the Group
    // Input in a source's place.
    let graph = place.graph(doc)?;
    let mut links = Vec::new();
    for node in &originals {
        for index in 0..node.kind().input_count() {
            let to = SocketRef::new(node.id(), index);
            for (position, &link) in graph.links_into(to).iter().enumerate() {
                let Some(found) = graph.link_of(link) else {
                    continue;
                };
                let from = inside(found.from).or_else(|| {
                    let at = *crossing.source_index.get(&found.from)?;
                    Some(SocketRef::new(input, at))
                });
                let (Some(from), Some(to)) = (from, inside(to)) else {
                    continue;
                };
                links.push(Inner {
                    from,
                    to,
                    position,
                    entry: graph.merge_entry(link),
                    original: link,
                    status: graph.status(link),
                });
            }
        }
    }
    // Ids in the order of the links they stand for, so that a cycle among the grouped nodes
    // keeps its invalid link; each put in at its place.
    links.sort_by_key(|link| link.original);
    let ids: Vec<LinkId> = links.iter().map(|_| inner.new_link_id()).collect();
    let mut made: Vec<(Inner, LinkId)> = links.into_iter().zip(ids).collect();
    made.sort_by_key(|(link, _)| (link.to, link.position));
    for (link, made) in made {
        if !inner.insert_link(
            Link {
                id: made,
                from: link.from,
                to: link.to,
            },
            usize::MAX,
        ) {
            return Err(OpError::Inexact);
        }
        set_entry(inner, link.to.node, made, link.entry);
        expected.add(Place(Some(id)), made, link.status);
    }
    for (index, &from) in crossing.ends.iter().enumerate() {
        if let Some(from) = inside(from) {
            let made = inner
                .link(from, SocketRef::new(output, index))
                .map_err(|_| OpError::Inexact)?;
            let same = Some(LinkStatus::Valid(Conversion::Same));
            expected.add(Place(Some(id)), made.id, same);
        }
    }
    // What a grouped node referred to enters by the group's input for it.
    for &(holder, at) in &crossing.holders {
        let Some(to) = inside(holder) else {
            continue;
        };
        let from = SocketRef::new(input, crossing.sources.len() + at);
        let made = inner.link(from, to).map_err(|_| OpError::Inexact)?;
        let same = Some(LinkStatus::Valid(Conversion::Same));
        expected.add(Place(Some(id)), made.id, same);
    }
    // The input and output beside the nodes, when they have places.
    let places: Vec<Point> = originals.iter().filter_map(|node| node.position).collect();
    if let Some(middle) = center(places.iter().copied()) {
        let left = places.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let right = places.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        for (end, x) in [(input, left - END_GAP), (output, right + END_GAP)] {
            if let Some(node) = inner.node_mut(end) {
                node.position = Some(Point::new(x, middle.y));
            }
        }
    }
    Ok((id, group))
}
