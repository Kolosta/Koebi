//! Node groups in a graph (ADR 0036): adding, using, renaming and removing them, and setting
//! their interface, the links and values on it renumbered.
//!
//! - **Ids:** a group's id is one of the graph defining it. A use finds the innermost graph
//!   defining its id, so that a graph defining an id of its own hides the outer group of that
//!   id from the graphs inside it.
//! - **Clock:** every change of a group, and every public access to change it, advances the
//!   graph's clock: what evaluates the group's uses sees that it may have changed. Edits reach a
//!   group's graph without it, and advance the clock once they apply, when they changed what
//!   evaluation reads there.
//! - **Finding a group.** A graph finds the groups its nodes use lexically: in the innermost
//!   graph defining their id, among itself and the graphs defining it. Edits, files, the
//!   evaluator ([`crate::eval`]'s scopes) and the values read through uses all find them so:
//!   a group's graph reads the same wherever it is used from.

use std::sync::Arc;

use super::{Graph, GroupId, GroupSocket, Interface, KindRef, LinkId, NodeGroup, NodeId, zero};
use crate::kind::Family;
use crate::kinds::swatch;
use crate::value::Value;

/// A change of a node group's interface: the interface it gets, and where each socket of the
/// old one goes ([`crate::Edit::SetInterface`]).
#[derive(Clone, Debug, PartialEq)]
pub struct InterfaceChange {
    /// The group.
    pub group: GroupId,
    /// Its new interface.
    pub interface: Interface,
    /// For each input of the old interface, its index in the new one; `None` when it goes. A
    /// socket kept keeps its type.
    pub inputs: Vec<Option<usize>>,
    /// For each output of the old interface, its index in the new one; `None` when it goes.
    pub outputs: Vec<Option<usize>>,
}

impl NodeGroup {
    /// The name of a group's Group Input node, as the group gets it: the interface translates
    /// it while it is kept.
    pub const INPUT_NAME: &'static str = "Group input";
    /// The name of a group's Group Output node, as the group gets it.
    pub const OUTPUT_NAME: &'static str = "Group output";
}

impl KindRef {
    /// Whether a node of this kind can lie in a node group's graph (ADR 0036): any kind but
    /// objects, pages, the document and swatch references, which hold or follow the document,
    /// and a group's input or output, of which its graph has one each.
    pub fn can_lie_in_group(&self) -> bool {
        match self {
            Self::Static(kind) => {
                !matches!(
                    kind.family,
                    Family::Document | Family::Page | Family::Object
                ) && kind.id != swatch::KIND.id
            }
            Self::Group { .. } | Self::Opaque(_) => true,
            Self::GroupInput(_) | Self::GroupOutput(_) => false,
        }
    }
}

impl Graph {
    /// Adds a node group named `name` with `interface`: a graph holding its Group input and
    /// Group output nodes.
    pub fn add_group(&mut self, name: impl Into<String>, interface: Interface) -> GroupId {
        let id = GroupId(self.fresh());
        let interface = Arc::new(interface);
        let mut graph = Self::new();
        graph.add(
            KindRef::GroupInput(interface.clone()),
            NodeGroup::INPUT_NAME,
        );
        graph.add(
            KindRef::GroupOutput(interface.clone()),
            NodeGroup::OUTPUT_NAME,
        );
        self.groups.insert(
            id,
            NodeGroup {
                name: name.into(),
                interface,
                graph,
            },
        );
        self.clock += 1;
        id
    }

    /// A node group named `name` with `interface` and a fresh id, not yet in the graph: what
    /// [`crate::Edit::AddGroup`] adds.
    ///
    /// # Panics
    ///
    /// Never: the group is made, then taken out at once.
    pub fn new_group(
        &mut self,
        name: impl Into<String>,
        interface: Interface,
    ) -> (GroupId, NodeGroup) {
        let id = self.add_group(name, interface);
        let group = self.groups.remove(&id).expect("just added");
        (id, group)
    }

    /// Puts back the node group `id`, as a file or an edit holds it. False when the id is
    /// taken.
    pub(crate) fn restore_group(&mut self, id: GroupId, group: NodeGroup) -> bool {
        if self.groups.contains_key(&id) {
            return false;
        }
        self.next = self.next.max(id.0);
        self.groups.insert(id, group);
        self.clock += 1;
        true
    }

    /// Removes the node group `id`, which no node should use ([`Self::is_used`]).
    pub(crate) fn remove_group(&mut self, id: GroupId) -> Option<NodeGroup> {
        let group = self.groups.remove(&id)?;
        self.clock += 1;
        Some(group)
    }

    /// The node groups, by id.
    pub fn groups(&self) -> impl Iterator<Item = (GroupId, &NodeGroup)> {
        self.groups.iter().map(|(id, group)| (*id, group))
    }

    /// The node group `id`.
    pub fn group(&self, id: GroupId) -> Option<&NodeGroup> {
        self.groups.get(&id)
    }

    /// The graph at `path` (ADR 0036): this one for an empty path, else the graph of its group
    /// `path[0]`, of that graph's group `path[1]`, and so on. `None` when a group is missing.
    pub fn graph_at(&self, path: &[GroupId]) -> Option<&Self> {
        path.iter()
            .try_fold(self, |graph, id| graph.group(*id).map(|group| &group.graph))
    }

    /// The node group `id`, to edit its nodes. The clock advances: what evaluates the group's
    /// uses sees that it may have changed (ADR 0036).
    pub fn group_mut(&mut self, id: GroupId) -> Option<&mut NodeGroup> {
        let group = self.groups.get_mut(&id)?;
        self.clock += 1;
        Some(group)
    }

    /// The graph of node group `id`, without advancing the clock: for fresh ids, which change
    /// nothing its uses read, and for edits, which advance it once they apply when they changed
    /// what its uses read ([`Self::group_changed`]).
    pub(crate) fn group_graph_mut(&mut self, id: GroupId) -> Option<&mut Self> {
        self.groups.get_mut(&id).map(|group| &mut group.graph)
    }

    /// Advances the clock after a change inside a node group's graph.
    pub(crate) const fn group_changed(&mut self) {
        self.clock += 1;
    }

    /// Adds a node using the node group `id`.
    pub fn use_group(&mut self, id: GroupId) -> Option<NodeId> {
        let group = self.groups.get(&id)?;
        let (name, interface) = (group.name.clone(), group.interface.clone());
        Some(self.add(
            KindRef::Group {
                group: id,
                interface,
            },
            name,
        ))
    }

    /// Whether a node uses the group `id` of this graph: one of its own, or one in a group's
    /// graph that does not define that id itself.
    pub fn is_used(&self, id: GroupId) -> bool {
        self.users(id).next().is_some() || self.inner_graphs(id).any(|graph| graph.is_used(id))
    }

    /// Whether evaluating the group `from` of this graph evaluates the group `target`: true when
    /// they are the same, or when `from` uses `target`, directly or through the groups it uses,
    /// as this graph finds them. A use of `from` inside `target` would then be a cycle.
    pub fn group_reaches(&self, from: GroupId, target: GroupId) -> bool {
        let mut seen = Vec::new();
        let mut stack = vec![from];
        while let Some(id) = stack.pop() {
            if id == target {
                return true;
            }
            if seen.contains(&id) {
                continue;
            }
            seen.push(id);
            if let Some(group) = self.group(id) {
                stack.extend(group.graph.nodes().filter_map(|node| match node.kind() {
                    KindRef::Group { group, .. } => Some(*group),
                    _ => None,
                }));
            }
        }
        false
    }

    /// Renames the node group `id`; returns its name before.
    pub(crate) fn rename_group(&mut self, id: GroupId, name: String) -> Option<String> {
        let group = self.groups.get_mut(&id)?;
        let old = core::mem::replace(&mut group.name, name);
        self.clock += 1;
        Some(old)
    }

    /// Sets a node group's interface as `change` says: its Group Input's outputs and its Group
    /// Output's inputs, and the sockets of every use, renumbered with the links and values on
    /// them. Returns the change that sets it back. `None`, nothing changed, when the group is
    /// missing, when the mappings do not fit the interfaces (a socket kept changes its type, two
    /// go to one place), or when a socket that goes holds a link, or an input that goes holds
    /// a value but its type's zero.
    ///
    /// Every use and both ends get a new revision: what reads them evaluates again.
    pub(crate) fn set_interface(&mut self, change: InterfaceChange) -> Option<InterfaceChange> {
        let InterfaceChange {
            group: id,
            interface,
            inputs,
            outputs,
        } = change;
        let group = self.groups.get(&id)?;
        let old = Arc::clone(&group.interface);
        if !fits(&old.inputs, &interface.inputs, &inputs)
            || !fits(&old.outputs, &interface.outputs, &outputs)
        {
            return None;
        }
        let ends: Vec<(NodeId, bool)> = group
            .graph
            .nodes()
            .filter_map(|node| match node.kind() {
                KindRef::GroupInput(_) => Some((node.id(), true)),
                KindRef::GroupOutput(_) => Some((node.id(), false)),
                _ => None,
            })
            .collect();
        // Inside, what enters the group leaves the Group Input, what leaves it enters the
        // Group Output.
        let is_inside_renumberable = ends.iter().all(|&(end, is_input)| {
            if is_input {
                group.graph.can_renumber(end, &[], &inputs)
            } else {
                group.graph.can_renumber(end, &outputs, &[])
            }
        });
        if !is_inside_renumberable || !self.can_renumber_uses(id, &inputs, &outputs) {
            return None;
        }
        let interface = Arc::new(interface);
        let group = self.groups.get_mut(&id)?;
        group.interface = Arc::clone(&interface);
        for (end, is_input) in ends {
            if is_input {
                let kind = KindRef::GroupInput(Arc::clone(&interface));
                group.graph.renumber(end, kind, &[], &inputs);
            } else {
                let kind = KindRef::GroupOutput(Arc::clone(&interface));
                group.graph.renumber(end, kind, &outputs, &[]);
            }
        }
        self.renumber_uses(id, &interface, &inputs, &outputs);
        self.clock += 1;
        Some(InterfaceChange {
            group: id,
            interface: (*old).clone(),
            inputs: inverse(&inputs, interface.inputs.len()),
            outputs: inverse(&outputs, interface.outputs.len()),
        })
    }

    /// The nodes of this graph using the group `id`.
    fn users(&self, id: GroupId) -> impl Iterator<Item = NodeId> + '_ {
        self.nodes()
            .filter(move |node| matches!(node.kind(), KindRef::Group { group, .. } if *group == id))
            .map(super::Node::id)
    }

    /// The graphs of this graph's groups in which the id `id` still names its group: those
    /// that do not define it themselves.
    fn inner_graphs(&self, id: GroupId) -> impl Iterator<Item = &Self> {
        self.groups
            .values()
            .map(|group| &group.graph)
            .filter(move |graph| !graph.groups.contains_key(&id))
    }

    /// Whether every use of group `id`, here and in the graphs inside, can be renumbered.
    fn can_renumber_uses(
        &self,
        id: GroupId,
        inputs: &[Option<usize>],
        outputs: &[Option<usize>],
    ) -> bool {
        self.users(id)
            .all(|user| self.can_renumber(user, inputs, outputs))
            && self
                .inner_graphs(id)
                .all(|graph| graph.can_renumber_uses(id, inputs, outputs))
    }

    /// Renumbers every use of group `id`, here and in the graphs inside, to `interface`.
    fn renumber_uses(
        &mut self,
        id: GroupId,
        interface: &Arc<Interface>,
        inputs: &[Option<usize>],
        outputs: &[Option<usize>],
    ) {
        let users: Vec<NodeId> = self.users(id).collect();
        for user in users {
            let kind = KindRef::Group {
                group: id,
                interface: Arc::clone(interface),
            };
            self.renumber(user, kind, inputs, outputs);
        }
        for group in self.groups.values_mut() {
            if !group.graph.groups.contains_key(&id) {
                group.graph.renumber_uses(id, interface, inputs, outputs);
            }
        }
    }

    /// Whether node `id`'s sockets can go where `inputs` and `outputs` say: none that goes
    /// holds a link, and no input that goes holds a value but its type's zero.
    fn can_renumber(
        &self,
        id: NodeId,
        inputs: &[Option<usize>],
        outputs: &[Option<usize>],
    ) -> bool {
        let Some(node) = self.node(id) else {
            return false;
        };
        let kept =
            |map: &[Option<usize>], index: usize| map.get(index).copied().flatten().is_some();
        let sockets = super::SocketRef::new(id, 0)..=super::SocketRef::new(id, usize::MAX);
        self.into
            .range(sockets.clone())
            .all(|(socket, _)| kept(inputs, socket.index))
            && self
                .out_of
                .range(sockets)
                .all(|(socket, _)| kept(outputs, socket.index))
            && node.inputs.iter().enumerate().all(|(index, value)| {
                kept(inputs, index)
                    || node
                        .kind()
                        .input(index)
                        .is_none_or(|(ty, _)| zero(ty) == *value)
            })
    }

    /// Gives node `id` the kind `kind`, its inputs and outputs going where `inputs` and
    /// `outputs` say, with their links and its values; inputs new to it start at their zero.
    /// What [`Self::can_renumber`] allowed.
    fn renumber(
        &mut self,
        id: NodeId,
        kind: KindRef,
        inputs: &[Option<usize>],
        outputs: &[Option<usize>],
    ) {
        self.index_references(id, false);
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        let values = core::mem::take(&mut node.inputs);
        node.inputs = (0..kind.input_count())
            .map(|index| kind.input(index).map_or(Value::None, |(ty, _)| zero(ty)))
            .collect();
        for (index, value) in values.into_iter().enumerate() {
            if let Some(Some(new)) = inputs.get(index)
                && let Some(slot) = node.inputs.get_mut(*new)
            {
                *slot = value;
            }
        }
        node.kind = kind;
        let range = super::SocketRef::new(id, 0)..=super::SocketRef::new(id, usize::MAX);
        let into: Vec<(super::SocketRef, Vec<LinkId>)> = self
            .into
            .range(range.clone())
            .map(|(socket, links)| (*socket, links.clone()))
            .collect();
        let out_of: Vec<(super::SocketRef, Vec<LinkId>)> = self
            .out_of
            .range(range)
            .map(|(socket, links)| (*socket, links.clone()))
            .collect();
        for (socket, _) in into.iter().chain(&out_of) {
            self.into.remove(socket);
            self.out_of.remove(socket);
        }
        for (socket, links) in into {
            let Some(Some(index)) = inputs.get(socket.index).copied() else {
                continue;
            };
            for link in &links {
                if let Some(link) = self.links.get_mut(link) {
                    link.to.index = index;
                }
            }
            self.into.insert(super::SocketRef::new(id, index), links);
        }
        for (socket, links) in out_of {
            let Some(Some(index)) = outputs.get(socket.index).copied() else {
                continue;
            };
            for link in &links {
                if let Some(link) = self.links.get_mut(link) {
                    link.from.index = index;
                }
            }
            self.out_of.insert(super::SocketRef::new(id, index), links);
        }
        self.index_references(id, true);
        self.touch(id);
        // Links' statuses read the sockets' types.
        self.restructured();
    }
}

/// Whether `map` sends each socket of `old` to a socket of `new` of its type, or nowhere, no
/// two to the same place.
fn fits(old: &[GroupSocket], new: &[GroupSocket], map: &[Option<usize>]) -> bool {
    if map.len() != old.len() {
        return false;
    }
    let mut taken = vec![false; new.len()];
    map.iter().zip(old).all(|(to, socket)| match to {
        None => true,
        Some(to) => match (new.get(*to), taken.get_mut(*to)) {
            (Some(target), Some(slot)) if !*slot && target.ty == socket.ty => {
                *slot = true;
                true
            }
            _ => false,
        },
    })
}

/// The mapping back of `map`, onto `count` sockets: where each new socket came from, `None`
/// for those it added.
fn inverse(map: &[Option<usize>], count: usize) -> Vec<Option<usize>> {
    let mut back = vec![None; count];
    for (old, new) in map.iter().enumerate() {
        if let Some(slot) = new.and_then(|new| back.get_mut(new)) {
            *slot = Some(old);
        }
    }
    back
}
