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

/// Whether `node` of the document's graph can go into a node group: of a kind a group may
/// hold, fed by no object, and no stack a page or an object holds.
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

/// The links an operation keeps or makes, by the graph holding them (`None` for the top graph,
/// or a group's) and their ids, with the status each must have for the document to draw the
/// same.
#[derive(Debug, Default)]
struct Expected(BTreeMap<(Option<GroupId>, LinkId), Option<LinkStatus>>);

impl Expected {
    /// The statuses the links of the top graph have, but those touching `leaving` nodes, which
    /// the operation accounts for: they must stay.
    fn kept(graph: &Graph, leaving: impl Fn(NodeId) -> bool) -> Self {
        Self(
            (graph.links())
                .filter(|link| !leaving(link.from.node) && !leaving(link.to.node))
                .map(|link| ((None, link.id), graph.status(link.id)))
                .collect(),
        )
    }

    /// Link `link` of the top graph must have `status`.
    fn top(&mut self, link: LinkId, status: Option<LinkStatus>) {
        self.0.insert((None, link), status);
    }

    /// Link `link` of group `group`'s graph must have `status`.
    fn inside(&mut self, group: GroupId, link: LinkId, status: Option<LinkStatus>) {
        self.0.insert((Some(group), link), status);
    }

    /// Checks that each link has its status.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] when one has another, or is missing.
    fn check(&self, doc: &Document) -> Result<(), OpError> {
        let top = doc.graph();
        let is_kept = self.0.iter().all(|(&(group, link), &status)| {
            let graph = match group {
                None => Some(top),
                Some(id) => top.group(id).map(|group| &group.graph),
            };
            graph.is_some_and(|graph| graph.link_of(link).is_some() && graph.status(link) == status)
        });
        if is_kept {
            Ok(())
        } else {
            Err(OpError::Inexact)
        }
    }

    /// Checks the links of the top graph touching `node`, about to go with it, and forgets
    /// them: those standing for them carry their statuses on.
    ///
    /// # Errors
    ///
    /// [`OpError::Inexact`] when one has not the status it must have.
    fn settle(&mut self, doc: &Document, node: NodeId) -> Result<(), OpError> {
        let graph = doc.graph();
        for link in graph.links_of(node) {
            let wanted = self.0.remove(&(None, link.id));
            if wanted.is_some_and(|status| status != graph.status(link.id)) {
                return Err(OpError::Inexact);
            }
        }
        Ok(())
    }
}

/// Links `from` to `to` of the top graph under the fresh id `id`, at `position` among its
/// input's links, with a Merge entry.
fn add_link(
    doc: &mut Document,
    id: LinkId,
    (from, to): (SocketRef, SocketRef),
    (position, entry): (usize, Option<MergeEntry>),
) -> Result<(), OpError> {
    doc.apply(Edit::Link(PlacedLink {
        link: Link { id, from, to },
        position,
        entry,
    }))?;
    Ok(())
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
