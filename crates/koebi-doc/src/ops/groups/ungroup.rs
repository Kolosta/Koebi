//! Ungrouping nodes ([`ungroup_nodes`]): a use's nodes copied back in its place, the links
//! through its interface made direct again.
//!
//! A value crossing the interface may be converted twice, by the link into the use and by the
//! link inside, or a link on either side may be invalid, its input then reading its own value.
//! A direct link is exact when one of the two converts nothing: it has the other's status, and
//! an input it leaves on its own value takes the one it read through the use. Otherwise the
//! interface's socket stays, as a value node of its type (a Float, a Vector or a Color) between
//! the two links, its own value the socket's: each link keeps its status. A socket of another
//! type that would need one is not ungrouped. The output side is in [`outputs`].

mod outputs;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koebi_geom::{Point, Vector};

use super::{Expected, Place, add_link, center};
use crate::document::Document;
use crate::edit::{Edit, EditError};
use crate::graph::{
    GroupId, GroupSocket, Interface, KindRef, LinkId, LinkStatus, MergeEntry, Node, NodeGroup,
    NodeId, SocketRef,
};
use crate::kind::NodeKind;
use crate::kinds::{color, float, vector};
use crate::ops::{OpError, transaction};
use crate::value::{Conversion, SocketType, Value};
use outputs::Leaving;

/// How far apart the value nodes an interface leaves stand, in the Node Graph's units.
const VALUE_GAP: f64 = 80.0;

/// Puts the nodes of each group use among `uses`, nodes of the graph at `at`, back in its
/// place, as one step (*Ungroup Nodes*): the links through its interface become direct links
/// again, and a group input the use left unlinked sets its value on the inputs it fed. Nodes
/// that use no group are passed over. A group no node uses any more goes with its last use. The
/// nodes put back are selected, in the graph at `at`. Returns them.
///
/// # Errors
///
/// When a group of the address is missing ([`EditError::Group`]) or the address leads inside
/// a group defining groups of its own ([`OpError::NestedGroups`]), when a node of `uses` is not
/// in the graph ([`OpError::NoNode`]), when none uses a group ([`OpError::NothingToUngroup`]),
/// when a group used is missing ([`EditError::Group`]) or defines groups of its own
/// ([`OpError::NestedGroups`]), when the document would not draw the same
/// ([`OpError::Inexact`]: the use is muted, a cycle runs through it, its group holds what only
/// a file puts in one or uses itself, a socket needing a value node has no kind of its type, or
/// an input cannot hold the value it read), or when an edit fails; nothing changes then.
pub fn ungroup_nodes(
    doc: &mut Document,
    at: &[GroupId],
    uses: &[NodeId],
) -> Result<Vec<NodeId>, OpError> {
    let place = Place::of(doc, at)?;
    let graph = place.graph(doc)?;
    // The groups are the document's: no graph of the place defines any.
    let top = doc.graph();
    let mut users = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for &user in uses {
        let node = graph.node(user).ok_or(OpError::NoNode(user))?;
        let KindRef::Group { group, .. } = node.kind() else {
            continue;
        };
        let found = top.group(*group).ok_or(EditError::Group(*group))?;
        if found.graph.groups().next().is_some() {
            return Err(OpError::NestedGroups(*group));
        }
        users.insert(user);
        groups.insert(*group);
    }
    if users.is_empty() {
        return Err(OpError::NothingToUngroup);
    }
    // Every link keeps its status, those of the uses too until each goes: ungrouping one may
    // change the links between the others.
    let mut expected = Expected::kept(graph, place, |_| false);
    transaction(doc, "Ungroup Nodes", |doc| {
        let mut put_back = Vec::new();
        for &user in &users {
            expected.settle(doc, place, user)?;
            put_back.extend(ungroup(doc, place, user, &mut expected)?);
        }
        for group in groups {
            if !doc.graph().is_used(group) {
                doc.apply(Edit::RemoveGroup(group))?;
            }
        }
        expected.check(doc)?;
        let mut selection = doc.selection().clone();
        selection.set_node_graph(at);
        selection.clear_nodes();
        for &node in &put_back {
            selection.select_node(node);
        }
        selection.set_active_node(put_back.first().copied());
        doc.select(selection, "Select");
        Ok(put_back)
    })
}

/// What enters an input of a use.
enum Enters {
    /// A link from `from`, of `status`; `own` is the use's value, read when it is invalid.
    Link {
        from: SocketRef,
        status: Option<LinkStatus>,
        own: Value,
    },
    /// The use's value, no link entering.
    Value(Value),
}

/// What stands for an input of the interface once its use is gone.
enum Stand {
    /// An output whose links stand exactly for those leaving the input inside: what entered by
    /// a link converting nothing, or a value node kept for the input.
    Out(SocketRef),
    /// What entered by a link from `from` of `status`, which every link inside takes without
    /// converting: linked directly, each input it feeds taking `own` for when it is invalid.
    Direct {
        from: SocketRef,
        status: Option<LinkStatus>,
        own: Value,
    },
    /// A value.
    Value(Value),
}

/// A link to make: from, to, its rank among its input's links and its place there
/// (`usize::MAX` for the end), its Merge entry, the link it stands for (whose id orders it) and
/// the status it must have.
struct Making {
    from: SocketRef,
    to: SocketRef,
    rank: usize,
    at: usize,
    entry: Option<MergeEntry>,
    order: LinkId,
    status: Option<LinkStatus>,
}

/// Whether `status` is a valid link converting nothing.
fn is_same(status: Option<LinkStatus>) -> bool {
    status == Some(LinkStatus::Valid(Conversion::Same))
}

/// Whether `status` is a valid link.
const fn is_valid(status: Option<LinkStatus>) -> bool {
    matches!(status, Some(LinkStatus::Valid(_)))
}

/// What a link of `status` gives its input of `value`: the value converted when it is valid
/// ([`Value::None`] when it cannot be, as evaluation reads it), `None` when it is invalid and
/// the input reads its own value.
fn through(status: Option<LinkStatus>, value: &Value) -> Option<Value> {
    match status {
        Some(LinkStatus::Valid(conversion)) => Some(conversion.apply(value).unwrap_or(Value::None)),
        _ => None,
    }
}

/// Makes input `to` of the graph at `place` read `value` while no valid link enters it, as it
/// read it through the use: as its own value, or for a multi-input, as nothing.
///
/// # Errors
///
/// [`OpError::Inexact`] when it cannot: a multi-input would read a value, or the input cannot
/// hold one of its type.
fn give(doc: &mut Document, place: Place, to: SocketRef, value: &Value) -> Result<(), OpError> {
    let node = (place.graph(doc)?.node(to.node)).ok_or(OpError::NoNode(to.node))?;
    let (_, is_multi) = node.kind().input(to.index).ok_or(OpError::Inexact)?;
    if is_multi {
        return if matches!(value, Value::None) {
            Ok(())
        } else {
            Err(OpError::Inexact)
        };
    }
    if node.input(to.index) == Some(value) {
        return Ok(());
    }
    let edit = Edit::SetInput {
        node: to.node,
        index: to.index,
        value: value.clone(),
    };
    match place.apply(doc, edit) {
        Err(OpError::Edit(EditError::BadInput(..))) => Err(OpError::Inexact),
        done => done,
    }
}

/// The value node of type `ty`, if there is one.
fn value_kind(ty: SocketType) -> Option<&'static NodeKind> {
    match ty {
        SocketType::Float => Some(float::KIND),
        SocketType::Vector => Some(vector::KIND),
        SocketType::Color => Some(color::KIND),
        _ => None,
    }
}

/// Makes `making`'s links in the graph at `place`: ids in the order of the links they stand
/// for, so that a cycle keeps its invalid link, each at its place.
fn make(
    doc: &mut Document,
    place: Place,
    mut making: Vec<Making>,
    expected: &mut Expected,
) -> Result<(), OpError> {
    making.sort_by_key(|link| link.order);
    let mut made: Vec<(LinkId, Making)> = making
        .into_iter()
        .map(|link| Ok((place.graph_mut(doc)?.new_link_id(), link)))
        .collect::<Result<_, OpError>>()?;
    made.sort_by_key(|(_, link)| (link.to, link.rank));
    for (id, link) in made {
        add_link(
            doc,
            (place, id),
            (link.from, link.to),
            (link.at, link.entry),
        )?;
        expected.add(place, id, link.status);
    }
    Ok(())
}

/// A use being ungrouped.
struct Ungrouping {
    /// The graph it lies in.
    place: Place,
    /// Its interface.
    interface: Arc<Interface>,
    /// Its group.
    group: NodeGroup,
    /// The Group Output it reads: the first.
    output: Option<NodeId>,
    /// The copies of the nodes inside, by original.
    copies: BTreeMap<NodeId, NodeId>,
    /// Where the first Group Input and the Group Output it reads stand, once put back.
    ends: (Option<Point>, Option<Point>),
    /// The nodes put back, value nodes among them.
    put_back: Vec<NodeId>,
}

impl Ungrouping {
    /// Whether `node` inside is a Group Input.
    fn is_input(&self, node: NodeId) -> bool {
        (self.group.graph.node(node))
            .is_some_and(|node| matches!(node.kind(), KindRef::GroupInput(_)))
    }

    /// The copy's socket of `socket` inside.
    fn outside(&self, socket: SocketRef) -> Option<SocketRef> {
        (self.copies.get(&socket.node)).map(|&copy| SocketRef::new(copy, socket.index))
    }

    /// Where the value node of socket `index` of the interface goes: below the Group Input
    /// (`is_input`) or the Group Output.
    fn place(&self, is_input: bool, index: usize) -> Option<Point> {
        let end = if is_input { self.ends.0 } else { self.ends.1 };
        #[allow(clippy::cast_precision_loss, reason = "an interface has few sockets")]
        let below = Vector::new(0.0, VALUE_GAP * index as f64);
        end.map(|at| at + below)
    }

    /// Keeps `socket` of the interface as a value node holding `own`, at `place`, linked from
    /// `from` by a link that must be of `status`; returns its output.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] when no value node is of the socket's type.
    fn value_node(
        &mut self,
        doc: &mut Document,
        (socket, own, place): (&GroupSocket, &Value, Option<Point>),
        (from, status): (SocketRef, Option<LinkStatus>),
        expected: &mut Expected,
    ) -> Result<SocketRef, OpError> {
        let kind = value_kind(socket.ty).ok_or(OpError::Inexact)?;
        let output = kind.pass_through_of(0).ok_or(OpError::Inexact)?;
        let name = if socket.name.is_empty() {
            kind.name
        } else {
            socket.name.as_str()
        };
        let mut node = (self.place.graph_mut(doc)?).new_node(KindRef::Static(kind), name);
        node.position = place;
        let id = node.id();
        self.place.apply(doc, Edit::AddNode(Box::new(node)))?;
        give(doc, self.place, SocketRef::new(id, 0), own)?;
        let link = self.place.graph_mut(doc)?.new_link_id();
        let into = SocketRef::new(id, 0);
        add_link(doc, (self.place, link), (from, into), (usize::MAX, None))?;
        expected.add(self.place, link, status);
        self.put_back.push(id);
        Ok(SocketRef::new(id, output))
    }

    /// Whether each of the `count` inputs of the interface may be linked directly: every link
    /// inside from it converts nothing and feeds no Group Output.
    fn direct(&self, count: usize) -> Vec<bool> {
        let inner = &self.group.graph;
        let mut direct = vec![true; count];
        for link in inner.links() {
            if !self.is_input(link.from.node) {
                continue;
            }
            let is_kept = is_same(inner.status(link.id))
                && (inner.node(link.to.node))
                    .is_some_and(|to| !matches!(to.kind(), KindRef::GroupOutput(_)));
            if !is_kept && let Some(slot) = direct.get_mut(link.from.index) {
                *slot = false;
            }
        }
        direct
    }

    /// What stands for each input of the interface, from what is `entering` it.
    fn stands(
        &mut self,
        doc: &mut Document,
        entering: Vec<Enters>,
        expected: &mut Expected,
    ) -> Result<Vec<Stand>, OpError> {
        let direct = self.direct(entering.len());
        let mut stands = Vec::with_capacity(entering.len());
        for (index, enters) in entering.into_iter().enumerate() {
            stands.push(match enters {
                Enters::Value(value) => Stand::Value(value),
                Enters::Link { from, status, .. } if is_same(status) => Stand::Out(from),
                Enters::Link { from, status, own } if direct[index] => {
                    Stand::Direct { from, status, own }
                }
                Enters::Link { from, status, own } => {
                    let interface = Arc::clone(&self.interface);
                    let socket = interface.inputs.get(index).ok_or(OpError::Inexact)?;
                    let kept = (socket, &own, self.place(true, index));
                    Stand::Out(self.value_node(doc, kept, (from, status), expected)?)
                }
            });
        }
        Ok(stands)
    }

    /// Links the copies as their originals were inside, from what `stands` for the interface's
    /// inputs.
    fn link_inside(
        &self,
        doc: &mut Document,
        stands: &[Stand],
        expected: &mut Expected,
    ) -> Result<(), OpError> {
        let inner = &self.group.graph;
        let mut making = Vec::new();
        for (&original, &copy) in &self.copies {
            let Some(node) = inner.node(original) else {
                continue;
            };
            for index in 0..node.kind().input_count() {
                let target = SocketRef::new(copy, index);
                let into = inner.links_into(SocketRef::new(original, index));
                for (rank, &link) in into.iter().enumerate() {
                    let Some(found) = inner.link_of(link) else {
                        continue;
                    };
                    let status = inner.status(link);
                    let from = if self.is_input(found.from.node) {
                        match stands.get(found.from.index) {
                            Some(Stand::Out(from)) => Some((*from, status)),
                            Some(Stand::Direct { from, status, own }) => {
                                if !is_valid(*status) {
                                    give(doc, self.place, target, own)?;
                                }
                                Some((*from, *status))
                            }
                            Some(Stand::Value(value)) => {
                                if let Some(value) = through(status, value) {
                                    give(doc, self.place, target, &value)?;
                                }
                                None
                            }
                            None => None,
                        }
                    } else {
                        self.outside(found.from).map(|from| (from, status))
                    };
                    if let Some((from, status)) = from {
                        making.push(Making {
                            from,
                            to: target,
                            rank,
                            at: usize::MAX,
                            entry: inner.merge_entry(link),
                            order: link,
                            status,
                        });
                    }
                }
            }
        }
        make(doc, self.place, making, expected)
    }
}

/// Puts the nodes of the use `user` back in its place; returns them, the value nodes its
/// interface leaves among them. What the links made must keep goes to `expected`.
fn ungroup(
    doc: &mut Document,
    place: Place,
    user: NodeId,
    expected: &mut Expected,
) -> Result<Vec<NodeId>, OpError> {
    let top = doc.graph();
    let graph = place.graph(doc)?;
    let node = graph.node(user).ok_or(OpError::NoNode(user))?;
    let KindRef::Group {
        group: id,
        interface,
    } = node.kind()
    else {
        return Err(OpError::WrongKind(user));
    };
    let group = top.group(*id).ok_or(EditError::Group(*id))?.clone();
    let inside: Vec<&Node> = (group.graph.nodes())
        .filter(|node| {
            !matches!(
                node.kind(),
                KindRef::GroupInput(_) | KindRef::GroupOutput(_)
            )
        })
        .collect();
    // Muted, the use gives what its inputs take. What only a file puts in a group gives
    // nothing there, and would draw once out: an object, or a use of the group inside itself.
    // A link from the use into itself closes a cycle.
    let is_inexact = node.is_muted()
        || inside.iter().any(|node| match node.kind() {
            KindRef::Group { group: used, .. } => top.group_reaches(*used, *id),
            kind => !kind.can_lie_in_group(),
        })
        || (graph.links_of(user)).any(|link| link.from.node == user && link.to.node == user);
    if is_inexact {
        return Err(OpError::Inexact);
    }
    let entering: Vec<Enters> = (0..node.kind().input_count())
        .map(|index| {
            let own = node.input(index).cloned().unwrap_or(Value::None);
            let into = graph.links_into(SocketRef::new(user, index));
            match into.first().and_then(|link| graph.link_of(*link)) {
                Some(link) => Enters::Link {
                    from: link.from,
                    status: graph.status(link.id),
                    own,
                },
                None => Enters::Value(own),
            }
        })
        .collect();
    let leaving = Leaving::of(graph, user);
    let middle = center(inside.iter().filter_map(|node| node.position));
    let offset = match (node.position, middle) {
        (Some(at), Some(middle)) => at - middle,
        _ => Vector::ZERO,
    };
    let outputs = node.kind().output_count();
    let originals: Vec<Node> = inside.into_iter().cloned().collect();
    let output = (group.graph.nodes())
        .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
        .map(Node::id);
    let put = |end: Option<&Node>| end.and_then(|end| end.position).map(|at| at + offset);
    let ends = (
        put((group.graph.nodes()).find(|node| matches!(node.kind(), KindRef::GroupInput(_)))),
        put(output.and_then(|output| group.graph.node(output))),
    );
    let mut ungrouping = Ungrouping {
        place,
        interface: Arc::clone(interface),
        group,
        output,
        copies: BTreeMap::new(),
        ends,
        put_back: Vec::new(),
    };
    for original in &originals {
        let mut copy = place.graph_mut(doc)?.copy_node(original);
        copy.position = original.position.map(|place| place + offset);
        ungrouping.copies.insert(original.id(), copy.id());
        ungrouping.put_back.push(copy.id());
        place.apply(doc, Edit::AddNode(Box::new(copy)))?;
    }
    let stands = ungrouping.stands(doc, entering, expected)?;
    ungrouping.link_inside(doc, &stands, expected)?;
    let gives = ungrouping.gives(&stands, outputs)?;
    place.apply(doc, Edit::RemoveNode(user))?;
    ungrouping.link_leaving(doc, leaving, &gives, expected)?;
    Ok(ungrouping.put_back)
}
