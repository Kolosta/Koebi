//! Node groups made of nodes, and nodes put back from groups (ADR 0036): [`group_nodes`], the
//! Node Graph's Ctrl+G, and [`ungroup_nodes`], its Ctrl+Alt+G. Each is one step, and the
//! document draws the same after it as before, or nothing changes.
//!
//! - **What goes in:** the nodes a group may hold ([`KindRef::can_lie_in_group`]) that no
//!   object feeds and that are no stack: the stacks, coverages and layers made of objects, and
//!   the stacks pages and objects hold, stay where they are.
//! - **The interface:** each output outside feeding grouped nodes becomes an input of the
//!   group, of its type; each grouped output feeding nodes outside becomes an output, of its
//!   type. Values cross unchanged, and conversions stay inside, where they were.
//! - **Places:** links into multi-inputs keep their place in the input's list, and their Merge
//!   entries. Nodes keep their places in the Node Graph, the use lying at their center.
//! - **Exactness:** every link keeps its status, and every link made has the status of the one
//!   it stands for: the same conversion, or the same reason to be invalid. Links are made in the
//!   order of those they stand for, so that a cycle keeps the same invalid link. An operation
//!   that cannot keep them, as when a cycle would run through the group's use, changes nothing
//!   and says so ([`OpError::Inexact`]).

mod group;
#[cfg(test)]
mod tests;
mod ungroup;

pub use group::group_nodes;
pub use ungroup::ungroup_nodes;

use std::collections::BTreeMap;

use koebi_geom::{Point, Vector};

use super::OpError;
use crate::document::Document;
use crate::edit::{Edit, PlacedLink};
use crate::graph::{
    Graph, GroupId, GroupSocket, KindRef, Link, LinkId, LinkStatus, MergeEntry, NodeId, Settings,
    SocketRef,
};
use crate::kinds::{group_object, merge, page};
use crate::transforms;
use crate::value::{Quantity, SocketType};

/// Whether `node` of `graph`, the top graph or a group's, can go into a node group: of a kind
/// a group may hold, fed by no object, and no stack a page or an object holds.
pub fn can_group(graph: &Graph, node: NodeId) -> bool {
    let Some(found) = graph.node(node) else {
        return false;
    };
    found.kind().can_lie_in_group()
        && !is_held_stack(graph, node)
        && (0..found.kind().input_count()).all(|index| {
            graph
                .links_into(SocketRef::new(node, index))
                .iter()
                .filter_map(|link| graph.link_of(*link))
                .all(|link| transforms::placement(graph, link.from.node).is_none())
        })
}

/// Whether `node` is a Merge feeding a page, an object or a group object: a stack holding what
/// they draw, empty or not. Grouped, it would leave them nothing to add objects to.
fn is_held_stack(graph: &Graph, node: NodeId) -> bool {
    let is_merge = graph.node(node).is_some_and(
        |found| matches!(found.kind(), KindRef::Static(kind) if kind.id == merge::KIND.id),
    );
    is_merge
        && graph.links_of(node).any(|link| {
            link.from.node == node
                && graph.node(link.to.node).is_some_and(|holder| {
                    transforms::placement(graph, holder.id()).is_some()
                        || matches!(
                            holder.kind(),
                            KindRef::Static(kind)
                                if kind.id == page::KIND.id || kind.id == group_object::KIND.id
                        )
                })
        })
}

/// Where entering the use `node`, a node of the graph at `at`, leads (ADR 0036): the address of
/// its group's graph, the group found as the evaluator finds it, in the innermost graph of `at`'s
/// that defines its id. `None` when `node` is not a use there, or its group is missing.
pub fn entered(doc: &Document, at: &[GroupId], node: NodeId) -> Option<Vec<GroupId>> {
    let (depth, group) = entered_group(doc, at, node)?;
    let mut path = at[..depth].to_vec();
    path.push(group);
    Some(path)
}

/// Where entering the use `node` of the graph at `at` leads, as [`entered`] finds it, without
/// making the address: how many of `at`'s groups it keeps, then its group. The address is
/// `at[..depth]` followed by that group.
pub fn entered_group(doc: &Document, at: &[GroupId], node: NodeId) -> Option<(usize, GroupId)> {
    let KindRef::Group { group, .. } = doc.graph_at(at)?.node(node)?.kind() else {
        return None;
    };
    let depth = (0..=at.len()).rev().find(|&depth| {
        doc.graph_at(&at[..depth])
            .is_some_and(|graph| graph.group(*group).is_some())
    })?;
    Some((depth, *group))
}

/// The graph an operation of this module acts in (ADR 0036): the document's, or the graph of
/// one of its node groups. Deeper graphs, of groups defined inside groups, come from files
/// only: grouping or ungrouping there is refused, as the groups their nodes use could be found
/// elsewhere once they move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place(Option<GroupId>);

impl Place {
    /// The graph at address `at`.
    ///
    /// # Errors
    ///
    /// When a group of the address is missing ([`EditError::Group`]), or the address leads
    /// inside a group defining groups of its own ([`OpError::NestedGroups`]).
    fn of(doc: &Document, at: &[GroupId]) -> Result<Self, OpError> {
        let graph = super::graph_at(doc, at)?;
        let Some(&id) = at.first() else {
            return Ok(Self(None));
        };
        if at.len() > 1 || graph.groups().next().is_some() {
            return Err(OpError::NestedGroups(id));
        }
        Ok(Self(Some(id)))
    }

    /// Its address.
    fn path(&self) -> &[GroupId] {
        self.0.as_slice()
    }

    /// Its graph.
    ///
    /// # Errors
    ///
    /// When its group is missing ([`EditError::Group`]).
    fn graph<'a>(&self, doc: &'a Document) -> Result<&'a Graph, OpError> {
        super::graph_at(doc, self.path())
    }

    /// Its graph, for fresh ids.
    ///
    /// # Errors
    ///
    /// When its group is missing ([`EditError::Group`]).
    fn graph_mut<'a>(&self, doc: &'a mut Document) -> Result<&'a mut Graph, OpError> {
        super::graph_mut_at(doc, self.path())
    }

    /// Applies `edit` in its graph.
    ///
    /// # Errors
    ///
    /// When the edit fails.
    fn apply(&self, doc: &mut Document, edit: Edit) -> Result<(), OpError> {
        doc.apply(Edit::within(self.path(), edit))?;
        Ok(())
    }
}

/// The links an operation keeps or makes, by the graph holding them (the top graph, or a
/// group's: a [`Place`]) and their ids, with the status each must have for the document to draw
/// the same.
#[derive(Debug, Default)]
struct Expected(BTreeMap<(Option<GroupId>, LinkId), Option<LinkStatus>>);

impl Expected {
    /// The statuses the links of `graph`, at `place`, have, but those touching `leaving` nodes,
    /// which the operation accounts for: they must stay.
    fn kept(graph: &Graph, place: Place, leaving: impl Fn(NodeId) -> bool) -> Self {
        Self(
            (graph.links())
                .filter(|link| !leaving(link.from.node) && !leaving(link.to.node))
                .map(|link| ((place.0, link.id), graph.status(link.id)))
                .collect(),
        )
    }

    /// Link `link` of the graph at `place` must have `status`.
    fn add(&mut self, place: Place, link: LinkId, status: Option<LinkStatus>) {
        self.0.insert((place.0, link), status);
    }

    /// Checks that each link has its status.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] when one has another, or is missing.
    fn check(&self, doc: &Document) -> Result<(), OpError> {
        let is_kept = self.0.iter().all(|(&(group, link), &status)| {
            Place(group)
                .graph(doc)
                .is_ok_and(|graph| graph.link_of(link).is_some() && graph.status(link) == status)
        });
        if is_kept {
            Ok(())
        } else {
            Err(OpError::Inexact)
        }
    }

    /// Checks the links of the graph at `place` touching `node`, about to go with it, and
    /// forgets them: those standing for them carry their statuses on.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] when one has not the status it must have, [`EditError::Group`] when
    /// the place's group is missing.
    fn settle(&mut self, doc: &Document, place: Place, node: NodeId) -> Result<(), OpError> {
        let graph = place.graph(doc)?;
        for link in graph.links_of(node) {
            let wanted = self.0.remove(&(place.0, link.id));
            if wanted.is_some_and(|status| status != graph.status(link.id)) {
                return Err(OpError::Inexact);
            }
        }
        Ok(())
    }
}

/// Links `from` to `to` of the graph at `place` under the fresh id `id`, at `position` among
/// its input's links, with a Merge entry.
fn add_link(
    doc: &mut Document,
    (place, id): (Place, LinkId),
    (from, to): (SocketRef, SocketRef),
    (position, entry): (usize, Option<MergeEntry>),
) -> Result<(), OpError> {
    let link = Edit::Link(PlacedLink {
        link: Link { id, from, to },
        position,
        entry,
    });
    place.apply(doc, link)
}

/// Sets the Merge entry of link `id` into `node`, when it enters a Merge.
fn set_entry(graph: &mut Graph, node: NodeId, id: LinkId, entry: Option<MergeEntry>) {
    if let Some(entry) = entry
        && let Some(target) = graph.node_mut(node)
        && let Settings::Merge(entries) = &mut target.settings
    {
        entries.insert(id, entry);
    }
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

/// The name and quantity of output `index` of `kind`: a pass-through output has its input's
/// quantity.
fn output_socket(kind: &KindRef, index: usize) -> (String, Quantity) {
    let interface = |sockets: &[GroupSocket]| {
        sockets
            .get(index)
            .map_or((String::new(), Quantity::Scalar), |socket| {
                (socket.name.clone(), socket.quantity)
            })
    };
    match kind {
        KindRef::Static(kind) => {
            let name = kind
                .output(index)
                .map_or_else(String::new, |(name, _)| name.to_owned());
            let quantity = (0..kind.inputs.len())
                .find(|&input| kind.pass_through_of(input) == Some(index))
                .map_or(Quantity::Scalar, |input| kind.inputs[input].quantity);
            (name, quantity)
        }
        KindRef::Group { interface: own, .. } => interface(&own.outputs),
        KindRef::GroupInput(own) => interface(&own.inputs),
        KindRef::GroupOutput(_) => (String::new(), Quantity::Scalar),
        KindRef::Opaque(opaque) => (
            opaque
                .outputs
                .get(index)
                .map_or_else(String::new, |socket| socket.name.clone()),
            Quantity::Scalar,
        ),
    }
}
