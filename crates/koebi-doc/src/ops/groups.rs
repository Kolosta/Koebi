//! Node groups made of nodes, and nodes put back from groups (ADR 0036): [`group_nodes`], the
//! Node Graph's Ctrl+G, and [`ungroup_nodes`], its Ctrl+Alt+G. Each is one step, and the
//! document draws the same after it as before.
//!
//! - **What goes in:** the nodes a group may hold ([`KindRef::can_lie_in_group`]) that no
//!   object feeds: the stacks, coverages and layers made of objects stay with them.
//! - **The interface:** each output outside feeding grouped nodes becomes an input of the
//!   group, of its type; each grouped output feeding nodes outside becomes an output, of its
//!   type. Values cross unchanged, and conversions stay inside, where they were.
//! - **Places:** links into multi-inputs keep their place in the input's list, and their Merge
//!   entries. Nodes keep their places in the Node Graph, the use lying at their center.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koebi_geom::{Point, Vector};

use super::{OpError, transaction};
use crate::document::Document;
use crate::edit::{Edit, PlacedLink};
use crate::graph::{
    Graph, GroupId, GroupSocket, Interface, KindRef, Link, LinkStatus, MergeEntry, Node, NodeId,
    Settings, SocketRef,
};
use crate::transforms;
use crate::value::{Quantity, SocketType, Value};

/// How far a group's input and output stand from its nodes, in the Node Graph's units.
const END_GAP: f64 = 240.0;

/// A link with its place in its input's list and its Merge entry, as it was.
type Placed = (Link, usize, Option<MergeEntry>);

/// The links into an input, in order: each one's source and Merge entry.
type Entering = Vec<(SocketRef, Option<MergeEntry>)>;

/// Whether `node` of the document's graph can go into a node group: of a kind a group may
/// hold, and fed by no object.
pub fn can_group(graph: &Graph, node: NodeId) -> bool {
    let Some(found) = graph.node(node) else {
        return false;
    };
    found.kind().can_lie_in_group()
        && (0..found.kind().input_count()).all(|index| {
            graph
                .links_into(SocketRef::new(node, index))
                .iter()
                .filter_map(|link| graph.link_of(*link))
                .all(|link| transforms::placement(graph, link.from.node).is_none())
        })
}

/// Turns the nodes of `nodes` that can go into a group ([`can_group`]) into a node group named
/// `name`, used in their place, as one step (*Group Nodes*). The others stay where they are.
/// The use is selected alone, and active. Returns it.
///
/// # Errors
///
/// When a node of `nodes` is not in the document's graph ([`OpError::NoNode`]), when none can
/// go into a group ([`OpError::NothingToGroup`]), or when an edit fails; nothing changes then.
pub fn group_nodes(doc: &mut Document, nodes: &[NodeId], name: &str) -> Result<NodeId, OpError> {
    let graph = doc.graph();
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
    let interface = crossing.interface(graph);
    let center = center(
        grouped
            .iter()
            .filter_map(|&node| graph.node(node)?.position),
    );
    transaction(doc, "Group Nodes", |doc| {
        let (id, group) = made_group(doc, &grouped, &crossing, (name, interface))?;
        let interface = Arc::clone(&group.interface);
        doc.apply(Edit::AddGroup {
            id,
            group: Box::new(group),
        })?;
        for &node in &grouped {
            doc.apply(Edit::RemoveNode(node))?;
        }
        let mut user = (doc.graph_mut()).new_node(
            KindRef::Group {
                group: id,
                interface,
            },
            name,
        );
        user.position = center;
        let user_id = user.id();
        doc.apply(Edit::AddNode(Box::new(user)))?;
        for (index, from) in crossing.sources.iter().enumerate() {
            add_link(
                doc,
                *from,
                SocketRef::new(user_id, index),
                (usize::MAX, None),
            )?;
        }
        for &(link, position, entry) in &crossing.out_by_place() {
            let index = crossing.output_of(link.from);
            add_link(
                doc,
                SocketRef::new(user_id, index),
                link.to,
                (position, entry),
            )?;
        }
        let mut selection = doc.selection().clone();
        selection.clear_nodes();
        selection.select_node(user_id);
        selection.set_active_node(Some(user_id));
        doc.select(selection, "Select");
        Ok(user_id)
    })
}

/// The links crossing the edge of a set of nodes to group, and the interface they make.
struct Crossing {
    /// The outputs outside feeding grouped nodes, each once, in the order of the nodes they
    /// feed: the group's inputs.
    sources: Vec<SocketRef>,
    /// The grouped outputs feeding nodes outside, each once, in the order of their nodes and
    /// indices: the group's outputs.
    ends: Vec<SocketRef>,
    /// The links from grouped outputs into nodes outside.
    out: Vec<Placed>,
}

impl Crossing {
    fn of(graph: &Graph, grouped: &BTreeSet<NodeId>) -> Self {
        let mut sources = Vec::new();
        let mut ends = Vec::new();
        let mut out = Vec::new();
        for &node in grouped {
            let count = graph.node(node).map_or(0, |n| n.kind().input_count());
            for index in 0..count {
                for link in graph.links_into(SocketRef::new(node, index)) {
                    if let Some(link) = graph.link_of(*link)
                        && !grouped.contains(&link.from.node)
                        && !sources.contains(&link.from)
                    {
                        sources.push(link.from);
                    }
                }
            }
            let mut leaving: Vec<&Link> = graph
                .links_of(node)
                .filter(|link| link.from.node == node && !grouped.contains(&link.to.node))
                .collect();
            leaving.sort_by_key(|link| (link.from.index, link.id));
            for link in leaving {
                if !ends.contains(&link.from) {
                    ends.push(link.from);
                }
                let position = graph.position_of(link.id).unwrap_or(usize::MAX);
                out.push((*link, position, graph.merge_entry(link.id)));
            }
        }
        Self { sources, ends, out }
    }

    /// The group's interface: an input for each source, of its type, named after the first
    /// input it feeds; an output for each end, of its type and name.
    fn interface(&self, graph: &Graph) -> Interface {
        let inputs = (self.sources.iter())
            .map(|&from| {
                let target = graph
                    .links()
                    .find(|link| link.from == from)
                    .map(|link| link.to);
                let (name, quantity) = target
                    .and_then(|to| Some(input_socket(graph.node(to.node)?.kind(), to.index)))
                    .unwrap_or_else(|| (String::new(), Quantity::Scalar));
                let ty = output_type(graph, from)
                    .filter(|ty| *ty != SocketType::Any)
                    .or_else(|| {
                        let to = target?;
                        Some(graph.node(to.node)?.kind().input(to.index)?.0)
                    })
                    .unwrap_or(SocketType::Any);
                GroupSocket { name, ty, quantity }
            })
            .collect();
        let outputs = (self.ends.iter())
            .map(|&from| GroupSocket {
                name: (graph.node(from.node))
                    .map_or_else(String::new, |node| output_name(node.kind(), from.index)),
                ty: output_type(graph, from).unwrap_or(SocketType::Any),
                quantity: Quantity::Scalar,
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
    fn output_of(&self, from: SocketRef) -> usize {
        self.ends.iter().position(|end| *end == from).unwrap_or(0)
    }
}

/// The node group the grouped nodes make: copies of them with their links among themselves,
/// linked from its Group Input and into its Group Output as `crossing` says.
fn made_group(
    doc: &mut Document,
    grouped: &BTreeSet<NodeId>,
    crossing: &Crossing,
    (name, interface): (&str, Interface),
) -> Result<(GroupId, crate::graph::NodeGroup), OpError> {
    let originals: Vec<Node> = (grouped.iter())
        .filter_map(|&node| doc.graph().node(node).cloned())
        .collect();
    // The links into each grouped input, in order, as they were.
    let mut entering: Vec<(SocketRef, Entering)> = Vec::new();
    for node in &originals {
        for index in 0..node.kind().input_count() {
            let to = SocketRef::new(node.id(), index);
            let links: Entering = (doc.graph().links_into(to).iter())
                .filter_map(|id| {
                    Some((doc.graph().link_of(*id)?.from, doc.graph().merge_entry(*id)))
                })
                .collect();
            if !links.is_empty() {
                entering.push((to, links));
            }
        }
    }
    let (id, mut group) = doc.graph_mut().new_group(name, interface);
    let inner = &mut group.graph;
    let (input, output) = group_ends(inner);
    let mut copies = BTreeMap::new();
    for node in &originals {
        let mut copy = inner.copy_node(node);
        copy.position = node.position;
        copies.insert(node.id(), copy.id());
        inner.insert_node(copy);
    }
    let inside = |socket: SocketRef| {
        copies
            .get(&socket.node)
            .map(|&copy| SocketRef::new(copy, socket.index))
    };
    for (to, links) in entering {
        let Some(to) = inside(to) else { continue };
        for (from, entry) in links {
            let from = inside(from).or_else(|| {
                let index = crossing.sources.iter().position(|source| *source == from)?;
                Some(SocketRef::new(input, index))
            });
            let Some(from) = from else { continue };
            let made = inner.link(from, to).map_err(|_| OpError::NoNode(to.node))?;
            set_entry(inner, to.node, made.id, entry);
        }
    }
    for (index, &from) in crossing.ends.iter().enumerate() {
        if let Some(from) = inside(from) {
            inner
                .link(from, SocketRef::new(output, index))
                .map_err(|_| OpError::NoNode(from.node))?;
        }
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

/// Puts the nodes of each group use of `uses` back in its place, as one step (*Ungroup Nodes*):
/// the links through its interface become direct links again, and a group input the use left
/// unlinked sets its value on the inputs it fed. A group no node uses any more goes with its
/// last use. The nodes put back are selected. Returns them.
///
/// # Errors
///
/// When a node of `uses` is not in the document's graph ([`OpError::NoNode`]) or uses no group
/// ([`OpError::WrongKind`]), when its group defines groups of its own
/// ([`OpError::Customized`]), or when an edit fails; nothing changes then.
pub fn ungroup_nodes(doc: &mut Document, uses: &[NodeId]) -> Result<Vec<NodeId>, OpError> {
    let graph = doc.graph();
    let mut groups = BTreeSet::new();
    for &user in uses {
        let node = graph.node(user).ok_or(OpError::NoNode(user))?;
        let KindRef::Group { group, .. } = node.kind() else {
            return Err(OpError::WrongKind(user));
        };
        let defines = graph
            .group(*group)
            .is_some_and(|group| group.graph.groups().next().is_some());
        if defines {
            return Err(OpError::Customized(
                "a node group that defines groups of its own",
            ));
        }
        groups.insert(*group);
    }
    let uses: BTreeSet<NodeId> = uses.iter().copied().collect();
    transaction(doc, "Ungroup Nodes", |doc| {
        let mut put_back = Vec::new();
        for &user in &uses {
            put_back.extend(ungroup(doc, user)?);
        }
        for group in groups {
            if !doc.graph().is_used(group) {
                doc.apply(Edit::RemoveGroup(group))?;
            }
        }
        let mut selection = doc.selection().clone();
        selection.clear_nodes();
        for &node in &put_back {
            selection.select_node(node);
        }
        selection.set_active_node(put_back.first().copied());
        doc.select(selection, "Select");
        Ok(put_back)
    })
}

/// Puts the nodes of the use `user` back in its place; returns them.
fn ungroup(doc: &mut Document, user: NodeId) -> Result<Vec<NodeId>, OpError> {
    let graph = doc.graph();
    let node = graph.node(user).ok_or(OpError::NoNode(user))?.clone();
    let KindRef::Group { group: id, .. } = node.kind() else {
        return Err(OpError::WrongKind(user));
    };
    let group = graph.group(*id).ok_or(OpError::WrongKind(user))?.clone();
    let inner = &group.graph;
    let (input, output) = group_ends(inner);
    // What enters the use, by input: a link's source, or the use's own value.
    let entering: Vec<Result<SocketRef, Value>> = (0..node.kind().input_count())
        .map(|index| {
            let to = SocketRef::new(user, index);
            graph
                .links_into(to)
                .first()
                .and_then(|link| graph.link_of(*link))
                .map(|link| link.from)
                .ok_or_else(|| node.input(index).cloned().unwrap_or(Value::None))
        })
        .collect();
    let mut leaving: Vec<Placed> = graph
        .links_of(user)
        .filter(|link| link.from.node == user)
        .map(|link| {
            let position = graph.position_of(link.id).unwrap_or(usize::MAX);
            (*link, position, graph.merge_entry(link.id))
        })
        .collect();
    leaving.sort_by_key(|(link, position, _)| (*position, link.id));
    // The nodes inside, but its input and output, where the use lies.
    let inside: Vec<&Node> = inner
        .nodes()
        .filter(|node| node.id() != input && node.id() != output)
        .collect();
    let offset = match (
        node.position,
        center(inside.iter().filter_map(|node| node.position)),
    ) {
        (Some(at), Some(middle)) => at - middle,
        _ => Vector::ZERO,
    };
    let mut copies = BTreeMap::new();
    let mut put_back = Vec::new();
    for original in &inside {
        let mut copy = doc.graph_mut().copy_node(original);
        copy.position = original.position.map(|place| place + offset);
        copies.insert(original.id(), copy.id());
        put_back.push(copy.id());
        doc.apply(Edit::AddNode(Box::new(copy)))?;
    }
    let outside = |socket: SocketRef| {
        copies
            .get(&socket.node)
            .map(|&copy| SocketRef::new(copy, socket.index))
    };
    // What a link from inside gives outside: a copy's output, what entered the use, or a value.
    let source = |from: SocketRef| -> Option<Result<SocketRef, Value>> {
        if from.node == input {
            entering.get(from.index).cloned()
        } else {
            outside(from).map(Ok)
        }
    };
    for original in &inside {
        for index in 0..original.kind().input_count() {
            let to = SocketRef::new(original.id(), index);
            let Some(target) = outside(to) else { continue };
            for link in inner.links_into(to) {
                let Some(found) = inner.link_of(*link) else {
                    continue;
                };
                let entry = inner.merge_entry(*link);
                match source(found.from) {
                    Some(Ok(from)) => add_link(doc, from, target, (usize::MAX, entry))?,
                    Some(Err(value)) => {
                        let converted = match inner.status(*link) {
                            Some(LinkStatus::Valid(conversion)) => conversion.apply(&value),
                            _ => None,
                        };
                        set_value(doc, target, converted)?;
                    }
                    None => {}
                }
            }
        }
    }
    // What the group's output gives each of its outputs.
    let ends: Vec<Option<Result<SocketRef, Value>>> = (0..node.kind().output_count())
        .map(|index| {
            let to = SocketRef::new(output, index);
            match inner
                .links_into(to)
                .first()
                .and_then(|link| inner.link_of(*link))
            {
                Some(link) => source(link.from),
                None => inner
                    .node(output)
                    .and_then(|end| end.input(index).cloned())
                    .map(Err),
            }
        })
        .collect();
    doc.apply(Edit::RemoveNode(user))?;
    for (link, position, entry) in leaving {
        match ends.get(link.from.index).cloned().flatten() {
            Some(Ok(from)) => add_link(doc, from, link.to, (position, entry))?,
            Some(Err(value)) => set_value(doc, link.to, Some(value))?,
            None => {}
        }
    }
    Ok(put_back)
}

/// Links `from` to `to` at `position` among its input's links, with a Merge entry.
fn add_link(
    doc: &mut Document,
    from: SocketRef,
    to: SocketRef,
    (position, entry): (usize, Option<MergeEntry>),
) -> Result<(), OpError> {
    let id = doc.graph_mut().new_link_id();
    doc.apply(Edit::Link(PlacedLink {
        link: Link { id, from, to },
        position,
        entry,
    }))?;
    Ok(())
}

/// Sets input `to` to `value` when it is of the input's type; leaves it otherwise.
fn set_value(doc: &mut Document, to: SocketRef, value: Option<Value>) -> Result<(), OpError> {
    let Some(value) = value else {
        return Ok(());
    };
    let fits = (doc.graph().node(to.node))
        .and_then(|node| node.kind().input(to.index))
        .is_some_and(|(ty, multi)| !multi && value.socket_type() == Some(ty));
    if fits {
        doc.apply(Edit::SetInput {
            node: to.node,
            index: to.index,
            value,
        })?;
    }
    Ok(())
}

/// Sets the Merge entry of link `id` into `node`, when it enters a Merge.
fn set_entry(graph: &mut Graph, node: NodeId, id: crate::graph::LinkId, entry: Option<MergeEntry>) {
    if let Some(entry) = entry
        && let Some(target) = graph.node_mut(node)
        && let Settings::Merge(entries) = &mut target.settings
    {
        entries.insert(id, entry);
    }
}

/// The Group Input and Group Output nodes of a group's `graph`; the first of each.
fn group_ends(graph: &Graph) -> (NodeId, NodeId) {
    let find = |is_input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map_or(NodeId(0), Node::id)
    };
    (find(true), find(false))
}

/// The center of `places`, `None` when there are none.
fn center(places: impl Iterator<Item = Point>) -> Option<Point> {
    let (sum, count) = places.fold((Vector::ZERO, 0.0), |(sum, count), place| {
        (sum + (place - Point::ORIGIN), count + 1.0)
    });
    (count > 0.0).then(|| Point::ORIGIN + sum / count)
}

/// The type of output `from`.
fn output_type(graph: &Graph, from: SocketRef) -> Option<SocketType> {
    graph.node(from.node)?.kind().output(from.index)
}

/// The name and quantity of input `index` of `kind`.
fn input_socket(kind: &KindRef, index: usize) -> (String, Quantity) {
    let interface = |sockets: &[GroupSocket]| {
        sockets
            .get(index)
            .map_or((String::new(), Quantity::Scalar), |socket| {
                (socket.name.clone(), socket.quantity)
            })
    };
    match kind {
        KindRef::Static(kind) => kind
            .inputs
            .get(index)
            .map_or((String::new(), Quantity::Scalar), |input| {
                (input.name.to_owned(), input.quantity)
            }),
        KindRef::Group { interface: own, .. } => interface(&own.inputs),
        KindRef::GroupOutput(own) => interface(&own.outputs),
        KindRef::GroupInput(_) => (String::new(), Quantity::Scalar),
        KindRef::Opaque(opaque) => (
            opaque
                .inputs
                .get(index)
                .map_or_else(String::new, |socket| socket.name.clone()),
            Quantity::Scalar,
        ),
    }
}

/// The name of output `index` of `kind`.
fn output_name(kind: &KindRef, index: usize) -> String {
    let interface = |sockets: &[GroupSocket]| {
        sockets
            .get(index)
            .map_or_else(String::new, |socket| socket.name.clone())
    };
    match kind {
        KindRef::Static(kind) => kind
            .output(index)
            .map_or_else(String::new, |(name, _)| name.to_owned()),
        KindRef::Group { interface: own, .. } => interface(&own.outputs),
        KindRef::GroupInput(own) => interface(&own.inputs),
        KindRef::GroupOutput(_) => String::new(),
        KindRef::Opaque(opaque) => opaque
            .outputs
            .get(index)
            .map_or_else(String::new, |socket| socket.name.clone()),
    }
}
