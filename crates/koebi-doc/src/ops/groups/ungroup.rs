//! Ungrouping nodes ([`ungroup_nodes`]): a use's nodes copied back in its place, the links
//! through its interface made direct again.
//!
//! A value crossing the interface may be converted twice, by the link into the use and by the
//! link inside, or a link on either side may be invalid, its input then taking its own value.
//! A direct link is exact when one of the two converts nothing: it has the other's status, and
//! an input it leaves on its own value takes the one it had through the use. Otherwise the
//! interface's socket stays, as a value node of its type (a Float, a Vector or a Color) between
//! the two links, its own value the socket's: each link keeps its status. A socket of another
//! type that would need one is not ungrouped.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koebi_geom::{Point, Vector};

use super::{Expected, add_link, center, check, kept, set_value};
use crate::document::Document;
use crate::edit::{Edit, EditError};
use crate::graph::{
    GroupSocket, Interface, KindRef, LinkId, LinkStatus, MergeEntry, Node, NodeGroup, NodeId,
    SocketRef,
};
use crate::kind::NodeKind;
use crate::kinds::{color, float, vector};
use crate::ops::{OpError, transaction};
use crate::value::{Conversion, SocketType, Value};

/// How far apart the value nodes an interface leaves stand, in the Node Graph's units.
const VALUE_GAP: f64 = 80.0;

/// Puts the nodes of each group use among `uses` back in its place, as one step (*Ungroup
/// Nodes*): the links through its interface become direct links again, and a group input the
/// use left unlinked sets its value on the inputs it fed. Nodes that use no group are passed
/// over. A group no node uses any more goes with its last use. The nodes put back are selected.
/// Returns them.
///
/// # Errors
///
/// When a node of `uses` is not in the document's graph ([`OpError::NoNode`]), none uses a
/// group ([`OpError::NothingToUngroup`]), a group is missing ([`EditError::Group`]) or defines
/// groups of its own ([`OpError::NestedGroups`]), when the document would not draw the same
/// ([`OpError::Inexact`]: the use is muted, a cycle runs through it, its group holds what only
/// a file puts in one, or a socket needing a value node has no kind of its type), or when an
/// edit fails; nothing changes then.
pub fn ungroup_nodes(doc: &mut Document, uses: &[NodeId]) -> Result<Vec<NodeId>, OpError> {
    let graph = doc.graph();
    let mut users = BTreeSet::new();
    let mut groups = BTreeSet::new();
    for &user in uses {
        let node = graph.node(user).ok_or(OpError::NoNode(user))?;
        let KindRef::Group { group, .. } = node.kind() else {
            continue;
        };
        let found = graph.group(*group).ok_or(EditError::Group(*group))?;
        if found.graph.groups().next().is_some() {
            return Err(OpError::NestedGroups(*group));
        }
        users.insert(user);
        groups.insert(*group);
    }
    if users.is_empty() {
        return Err(OpError::NothingToUngroup);
    }
    let mut expected = kept(graph, &|node| users.contains(&node));
    transaction(doc, "Ungroup Nodes", |doc| {
        let mut put_back = Vec::new();
        for &user in &users {
            settle(doc, user, &mut expected)?;
            put_back.extend(ungroup(doc, user, &mut expected)?);
        }
        for group in groups {
            if !doc.graph().is_used(group) {
                doc.apply(Edit::RemoveGroup(group))?;
            }
        }
        check(doc, &expected)?;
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

/// Checks the links made so far that touch `user`, about to go with it, and forgets them: the
/// links standing for them carry their statuses on.
///
/// # Errors
///
/// [`OpError::Inexact`] when one has not the status it must have.
fn settle(doc: &Document, user: NodeId, expected: &mut Vec<Expected>) -> Result<(), OpError> {
    let graph = doc.graph();
    let is_touching = |wanted: &Expected| {
        wanted.group.is_none()
            && graph
                .link_of(wanted.link)
                .is_some_and(|link| link.from.node == user || link.to.node == user)
    };
    let touching: Vec<Expected> = expected.iter().copied().filter(is_touching).collect();
    check(doc, &touching)?;
    expected.retain(|wanted| !is_touching(wanted));
    Ok(())
}

/// What enters an input of a use.
enum Enters {
    /// A link from `from`, of `status`; `own` is the use's value, taken when it is invalid.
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

/// What gives an output of the interface: what its Group Output input takes.
enum Gives {
    /// A link from `from`, of `status`; `own` is Group Output's value, taken when it is
    /// invalid.
    Link {
        from: SocketRef,
        status: Option<LinkStatus>,
        own: Value,
    },
    /// A value.
    Value(Value),
}

/// A link leaving a use: its id, the use's output, its input, its rank among the input's
/// links, its Merge entry and its status.
struct Leaving {
    id: LinkId,
    output: usize,
    to: SocketRef,
    rank: usize,
    entry: Option<MergeEntry>,
    status: Option<LinkStatus>,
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

/// What a link of `status` gives of `value`: converted when it is valid, `None` when it is not
/// and its input keeps its own value.
fn through(status: Option<LinkStatus>, value: &Value) -> Option<Value> {
    match status {
        Some(LinkStatus::Valid(conversion)) => conversion.apply(value),
        _ => None,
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

/// Makes `making`'s links: ids in the order of the links they stand for, so that a cycle keeps
/// its invalid link, each at its place.
fn make(
    doc: &mut Document,
    mut making: Vec<Making>,
    expected: &mut Vec<Expected>,
) -> Result<(), OpError> {
    making.sort_by_key(|link| link.order);
    let mut made: Vec<(LinkId, Making)> = making
        .into_iter()
        .map(|link| (doc.graph_mut().new_link_id(), link))
        .collect();
    made.sort_by_key(|(_, link)| (link.to, link.rank));
    for (id, link) in made {
        add_link(doc, id, (link.from, link.to), (link.at, link.entry))?;
        expected.push(Expected::top(id, link.status));
    }
    Ok(())
}

/// A use being ungrouped.
struct Ungrouping {
    /// Its interface.
    interface: Arc<Interface>,
    /// Its group.
    group: NodeGroup,
    /// The Group Output it reads: the first.
    output: Option<NodeId>,
    /// The copies of the nodes inside, by original.
    copies: BTreeMap<NodeId, NodeId>,
    /// Where the copies go from their originals.
    offset: Vector,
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

    /// Where the value node of socket `index` of the interface goes: below the place of the
    /// Group Input (`is_input`) or the Group Output inside.
    fn place(&self, is_input: bool, index: usize) -> Option<Point> {
        let end = self.group.graph.nodes().find(|node| match node.kind() {
            KindRef::GroupInput(_) => is_input,
            KindRef::GroupOutput(_) => !is_input && Some(node.id()) == self.output,
            _ => false,
        })?;
        #[allow(clippy::cast_precision_loss, reason = "an interface has few sockets")]
        let below = Vector::new(0.0, VALUE_GAP * index as f64);
        end.position.map(|at| at + self.offset + below)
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
        (socket, own, place): (&GroupSocket, Value, Option<Point>),
        (from, status): (SocketRef, Option<LinkStatus>),
        expected: &mut Vec<Expected>,
    ) -> Result<SocketRef, OpError> {
        let kind = value_kind(socket.ty).ok_or(OpError::Inexact)?;
        let output = kind.pass_through_of(0).ok_or(OpError::Inexact)?;
        let name = if socket.name.is_empty() {
            kind.name
        } else {
            socket.name.as_str()
        };
        let mut node = doc.graph_mut().new_node(KindRef::Static(kind), name);
        node.position = place;
        let id = node.id();
        doc.apply(Edit::AddNode(Box::new(node)))?;
        set_value(doc, SocketRef::new(id, 0), Some(own))?;
        let link = doc.graph_mut().new_link_id();
        add_link(doc, link, (from, SocketRef::new(id, 0)), (usize::MAX, None))?;
        expected.push(Expected::top(link, status));
        self.put_back.push(id);
        Ok(SocketRef::new(id, output))
    }

    /// Whether every link inside from input `index` of the interface converts nothing and
    /// feeds no Group Output.
    fn is_direct(&self, index: usize) -> bool {
        let inner = &self.group.graph;
        inner
            .links()
            .filter(|link| self.is_input(link.from.node) && link.from.index == index)
            .all(|link| {
                is_same(inner.status(link.id))
                    && inner
                        .node(link.to.node)
                        .is_some_and(|to| !matches!(to.kind(), KindRef::GroupOutput(_)))
            })
    }

    /// What stands for each input of the interface, from what is `entering` it.
    fn stands(
        &mut self,
        doc: &mut Document,
        entering: Vec<Enters>,
        expected: &mut Vec<Expected>,
    ) -> Result<Vec<Stand>, OpError> {
        let mut stands = Vec::with_capacity(entering.len());
        for (index, enters) in entering.into_iter().enumerate() {
            stands.push(match enters {
                Enters::Value(value) => Stand::Value(value),
                Enters::Link { from, status, .. } if is_same(status) => Stand::Out(from),
                Enters::Link { from, status, own } if self.is_direct(index) => {
                    Stand::Direct { from, status, own }
                }
                Enters::Link { from, status, own } => {
                    let interface = Arc::clone(&self.interface);
                    let socket = interface.inputs.get(index).ok_or(OpError::Inexact)?;
                    let kept = (socket, own, self.place(true, index));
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
        expected: &mut Vec<Expected>,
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
                                    set_value(doc, target, Some(own.clone()))?;
                                }
                                Some((*from, *status))
                            }
                            Some(Stand::Value(value)) => {
                                set_value(doc, target, through(status, value))?;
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
        make(doc, making, expected)
    }

    /// What gives each of the interface's `count` outputs, from what `stands` for its inputs.
    fn gives(&self, stands: &[Stand], count: usize) -> Result<Vec<Gives>, OpError> {
        let inner = &self.group.graph;
        (0..count)
            .map(|index| {
                let own = (self
                    .output
                    .and_then(|output| inner.node(output)?.input(index)))
                .cloned()
                .unwrap_or(Value::None);
                let feeding = self.output.and_then(|output| {
                    let link = *inner.links_into(SocketRef::new(output, index)).first()?;
                    Some((*inner.link_of(link)?, inner.status(link)))
                });
                let Some((link, status)) = feeding else {
                    return Ok(Gives::Value(own));
                };
                if !self.is_input(link.from.node) {
                    return Ok(match self.outside(link.from) {
                        Some(from) => Gives::Link { from, status, own },
                        None => Gives::Value(own),
                    });
                }
                match stands.get(link.from.index) {
                    Some(Stand::Out(from)) => Ok(Gives::Link {
                        from: *from,
                        status,
                        own,
                    }),
                    Some(Stand::Value(value)) => {
                        Ok(Gives::Value(through(status, value).unwrap_or(own)))
                    }
                    // An input feeding Group Output is never linked directly.
                    Some(Stand::Direct { .. }) | None => Err(OpError::Inexact),
                }
            })
            .collect()
    }

    /// Links what `gives` each output of the interface to the inputs the `leaving` links fed,
    /// each at its place.
    fn link_leaving(
        &mut self,
        doc: &mut Document,
        mut leaving: Vec<Leaving>,
        gives: &[Gives],
        expected: &mut Vec<Expected>,
    ) -> Result<(), OpError> {
        leaving.sort_by_key(|link| (link.to, link.rank));
        let is_all_same = |output: usize| {
            (leaving.iter())
                .filter(|link| link.output == output)
                .all(|link| is_same(link.status))
        };
        let mut kept: BTreeMap<usize, SocketRef> = BTreeMap::new();
        let mut gone: BTreeMap<SocketRef, usize> = BTreeMap::new();
        let mut making = Vec::new();
        for link in &leaving {
            let made = match gives.get(link.output) {
                None => None,
                Some(Gives::Value(value)) => {
                    set_value(doc, link.to, through(link.status, value))?;
                    None
                }
                Some(Gives::Link { from, status, .. }) if is_same(*status) => {
                    Some((*from, link.status))
                }
                Some(Gives::Link { from, status, own }) if is_all_same(link.output) => {
                    if !is_valid(*status) {
                        set_value(doc, link.to, Some(own.clone()))?;
                    }
                    Some((*from, *status))
                }
                Some(Gives::Link { from, status, own }) => {
                    let out = if let Some(&out) = kept.get(&link.output) {
                        out
                    } else {
                        let interface = Arc::clone(&self.interface);
                        let socket = interface.outputs.get(link.output);
                        let socket = socket.ok_or(OpError::Inexact)?;
                        let value = (socket, own.clone(), self.place(false, link.output));
                        let out = self.value_node(doc, value, (*from, *status), expected)?;
                        kept.insert(link.output, out);
                        out
                    };
                    Some((out, link.status))
                }
            };
            let before = gone.get(&link.to).copied().unwrap_or(0);
            match made {
                Some((from, status)) => making.push(Making {
                    from,
                    to: link.to,
                    rank: link.rank,
                    at: link.rank.saturating_sub(before),
                    entry: link.entry,
                    order: link.id,
                    status,
                }),
                None => *gone.entry(link.to).or_default() += 1,
            }
        }
        make(doc, making, expected)
    }
}

/// Puts the nodes of the use `user` back in its place; returns them, the value nodes its
/// interface leaves among them. What the links made must keep goes to `expected`.
fn ungroup(
    doc: &mut Document,
    user: NodeId,
    expected: &mut Vec<Expected>,
) -> Result<Vec<NodeId>, OpError> {
    let graph = doc.graph();
    let node = graph.node(user).ok_or(OpError::NoNode(user))?;
    let KindRef::Group { group, interface } = node.kind() else {
        return Err(OpError::WrongKind(user));
    };
    let group = graph.group(*group).ok_or(EditError::Group(*group))?.clone();
    let inside: Vec<&Node> = (group.graph.nodes())
        .filter(|node| {
            !matches!(
                node.kind(),
                KindRef::GroupInput(_) | KindRef::GroupOutput(_)
            )
        })
        .collect();
    // Muted, the use gives what its inputs take; what only a file puts in a group gives
    // nothing there, and would draw once out; a link from the use into itself closes a cycle.
    let is_inexact = node.is_muted()
        || inside.iter().any(|node| !node.kind().can_lie_in_group())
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
    let leaving: Vec<Leaving> = (graph.links_of(user))
        .filter(|link| link.from.node == user)
        .map(|link| Leaving {
            id: link.id,
            output: link.from.index,
            to: link.to,
            rank: graph.position_of(link.id).unwrap_or(0),
            entry: graph.merge_entry(link.id),
            status: graph.status(link.id),
        })
        .collect();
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
    let mut ungrouping = Ungrouping {
        interface: Arc::clone(interface),
        group,
        output,
        copies: BTreeMap::new(),
        offset,
        put_back: Vec::new(),
    };
    for original in &originals {
        let mut copy = doc.graph_mut().copy_node(original);
        copy.position = original.position.map(|place| place + offset);
        ungrouping.copies.insert(original.id(), copy.id());
        ungrouping.put_back.push(copy.id());
        doc.apply(Edit::AddNode(Box::new(copy)))?;
    }
    let stands = ungrouping.stands(doc, entering, expected)?;
    ungrouping.link_inside(doc, &stands, expected)?;
    let gives = ungrouping.gives(&stands, outputs)?;
    doc.apply(Edit::RemoveNode(user))?;
    ungrouping.link_leaving(doc, leaving, &gives, expected)?;
    Ok(ungrouping.put_back)
}
