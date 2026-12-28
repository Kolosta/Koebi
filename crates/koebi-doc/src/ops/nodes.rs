//! What the Node Graph editor does to nodes themselves, each as one step like any other
//! operation: their places ([`crate::Node::position`]), set where a user puts them or left to
//! the editor's automatic layout ([`place_nodes`]), removing them alone or with what only they
//! use ([`remove_nodes`], [`Reach`]), muting them ([`mute_nodes`]), hiding their unused sockets
//! or showing them ([`hide_unused`]) and showing their live previews or hiding them
//! ([`show_previews`]).
//!
//! Each acts in the graph at an address (ADR 0036): the document's top graph for an empty one,
//! a node group's graph otherwise, its edits wrapped in the [`Edit::InGroup`] edits reaching it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::Point;

use super::deleting::{forget, is_shown_object, remove_object, take_upstream};
use super::{Document, Edit, NodeId, OpError, delete, graph_at, page_stack, transaction};
use crate::graph::{Graph, GroupId, KindRef};
use crate::kind::Family;
use crate::transforms::{self, placement};

/// What removing nodes did ([`remove_nodes`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    /// How many of the nodes asked for went.
    pub removed: usize,
    /// How many stayed, which the document needs: its output, its pages and their stacks.
    pub kept: usize,
}

/// How far removing nodes reaches ([`remove_nodes`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The nodes alone, objects included: what fed them stays where it is, unlinked from them,
    /// to be used again. The Node Graph's X.
    Alone,
    /// The nodes with what only they use, up their inputs: an object as the Viewport deletes it
    /// ([`delete`]), any other node with the nodes that feed it alone. The Node Graph's
    /// *Delete with Inputs*.
    WithInputs,
}

/// Puts each node of `places`, nodes of the graph at `at`, where it says,
/// `None` leaving it to the editor's automatic layout, as one step: moving nodes in the editor.
/// A node listed twice goes where its last entry says; a place is finite. Returns how many
/// moved: none when each is there already, and no step then.
///
/// # Errors
///
/// When a node of `places` is not in the graph at `at` ([`OpError::NoNode`]), or a group of
/// the address is missing; nothing moves then.
pub fn place_nodes(
    doc: &mut Document,
    at: &[GroupId],
    places: &[(NodeId, Option<Point>)],
) -> Result<usize, OpError> {
    debug_assert!(
        places
            .iter()
            .all(|(_, at)| at.is_none_or(|at| at.x.is_finite() && at.y.is_finite())),
        "places are finite"
    );
    // Each node once, where its last entry puts it, and only those it moves.
    let graph = graph_at(doc, at)?;
    let mut moves = BTreeMap::new();
    for &(node, position) in places {
        graph.node(node).ok_or(OpError::NoNode(node))?;
        moves.insert(node, position);
    }
    moves.retain(|&node, position| {
        graph
            .node(node)
            .is_some_and(|held| held.position != *position)
    });
    if moves.is_empty() {
        return Ok(0);
    }
    transaction(doc, "Move Nodes", |doc| {
        for (&node, &position) in &moves {
            doc.apply(Edit::within(at, Edit::Move { node, position }))?;
        }
        Ok(moves.len())
    })
}

/// Removes `nodes`, nodes of the graph at `at`, as one step, as far as `reach` says: the Node
/// Graph's X ([`Reach::Alone`]) and *Delete with Inputs* ([`Reach::WithInputs`]). Their links go
/// with them. An object alone leaves its children where they are, their parent cleared, and
/// its collections; its coverages among another object's masks go with it, and a clip stack it
/// leaves empty goes. The document's output, its pages and their stacks, which the document
/// needs, stay: pages have commands of their own, and a page without its stack would hold no
/// object. With their inputs, objects on a page stay when only what they feed goes, and objects
/// kept aside in no page go with it. Inside a node group, its Group Input and Group Output
/// stay, as long as the group. A node listed twice, or gone with another before it, counts
/// once. Nothing changes, and no step, when none goes.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
pub fn remove_nodes(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    reach: Reach,
) -> Result<Removal, OpError> {
    let graph = graph_at(doc, at)?;
    let mut asked = BTreeSet::new();
    for &node in nodes {
        graph.node(node).ok_or(OpError::NoNode(node))?;
        asked.insert(node);
    }
    if !at.is_empty() {
        return remove_inside(doc, at, &asked, reach);
    }
    let stacks: BTreeSet<NodeId> = (graph.nodes())
        .filter_map(|page| page_stack(doc, page.id()))
        .collect();
    let (mut objects, others): (Vec<NodeId>, Vec<NodeId>) = asked
        .iter()
        .copied()
        .filter(|node| !stacks.contains(node) && !is_needed(graph, *node))
        .partition(|&node| placement(graph, node).is_some());
    // What an object holds goes before it, whichever was made first: a clip stack it empties
    // still has its holder then, and goes with it.
    objects.sort_by_key(|&object| Reverse(transforms::holders(graph, object).count()));
    let removed = objects.len() + others.len();
    let kept = asked.len() - removed;
    if removed == 0 {
        return Ok(Removal { removed, kept });
    }
    transaction(doc, "Remove nodes", |doc| {
        // Objects first, then what is left of the others.
        for object in objects {
            if doc.graph().node(object).is_some() {
                match reach {
                    Reach::Alone => remove_object(doc, object)?,
                    Reach::WithInputs => delete(doc, object)?,
                }
            }
        }
        let graph = doc.graph();
        let mut going: BTreeSet<NodeId> = (others.iter().copied())
            .filter(|&node| graph.node(node).is_some())
            .collect();
        if reach == Reach::WithInputs {
            let from = going.iter().copied().collect();
            take_upstream(graph, &mut going, from, |node| is_shown_object(graph, node));
            // Objects kept aside in no page may go with what they feed.
            forget(doc, &going)?;
        }
        for node in going {
            doc.apply(Edit::RemoveNode(node))?;
        }
        Ok(Removal { removed, kept })
    })
}

/// Mutes `nodes`, nodes of the graph at `at`, or unmutes them, as one step
/// (*Mute* or *Unmute*): the Node Graph's M ([ADR 0034]). Those whose kind cannot be muted
/// ([`crate::KindRef::can_mute`]) and those already so are passed over, a node listed twice
/// counting once. How many changed; nothing changes, and no step, when none does.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
///
/// [ADR 0034]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0034-muted-nodes.md
pub fn mute_nodes(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    muted: bool,
) -> Result<usize, OpError> {
    let graph = graph_at(doc, at)?;
    let mut changing = BTreeSet::new();
    for &node in nodes {
        let found = graph.node(node).ok_or(OpError::NoNode(node))?;
        if found.kind().can_mute() && found.is_muted() != muted {
            changing.insert(node);
        }
    }
    if changing.is_empty() {
        return Ok(0);
    }
    let label = if muted { "Mute" } else { "Unmute" };
    transaction(doc, label, |doc| {
        for &node in &changing {
            doc.apply(Edit::within(at, Edit::Mute { node, muted }))?;
        }
        Ok(changing.len())
    })
}

/// Hides the unused sockets of `nodes`, nodes of the graph at `at`, in the Node Graph editor,
/// or shows them, as one step (*Hide Unused Sockets* or *Show Unused Sockets*): the editor's
/// Ctrl+H ([ADR 0040]). Those already so are passed over, a node listed twice counting once.
/// How many changed; nothing changes, and no step, when none does.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
///
/// [ADR 0040]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0040-every-socket-shown-by-default.md
pub fn hide_unused(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    is_hidden: bool,
) -> Result<usize, OpError> {
    let graph = graph_at(doc, at)?;
    let mut changing = BTreeSet::new();
    for &node in nodes {
        let found = graph.node(node).ok_or(OpError::NoNode(node))?;
        if found.is_hiding_unused != is_hidden {
            changing.insert(node);
        }
    }
    if changing.is_empty() {
        return Ok(0);
    }
    let label = if is_hidden {
        "Hide Unused Sockets"
    } else {
        "Show Unused Sockets"
    };
    transaction(doc, label, |doc| {
        for &node in &changing {
            doc.apply(Edit::within(at, Edit::HideUnused { node, is_hidden }))?;
        }
        Ok(changing.len())
    })
}

/// Shows the live previews of `nodes`, nodes of the graph at `at`, in the Node Graph editor, or
/// hides them, as one step (*Show Previews* or *Hide Previews*): the editor's Shift+H ([ADR
/// 0037]). Nodes without an output a preview shows ([`crate::KindRef::preview_output`]) and
/// those already so are passed over, a node listed twice counting once. How many changed;
/// nothing changes, and no step, when none does.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
///
/// [ADR 0037]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0037-inspecting-values-in-the-node-graph.md
pub fn show_previews(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    is_shown: bool,
) -> Result<usize, OpError> {
    let graph = graph_at(doc, at)?;
    let mut changing = BTreeSet::new();
    for &node in nodes {
        let found = graph.node(node).ok_or(OpError::NoNode(node))?;
        if found.kind().preview_output().is_some() && found.is_showing_preview != is_shown {
            changing.insert(node);
        }
    }
    if changing.is_empty() {
        return Ok(0);
    }
    let label = if is_shown {
        "Show Previews"
    } else {
        "Hide Previews"
    };
    transaction(doc, label, |doc| {
        for &node in &changing {
            doc.apply(Edit::within(at, Edit::ShowPreview { node, is_shown }))?;
        }
        Ok(changing.len())
    })
}

/// Removes `asked`, nodes of the graph of a node group at `at`, but its Group Input and Group
/// Output, as one step and as far as `reach` says ([`remove_nodes`]).
fn remove_inside(
    doc: &mut Document,
    at: &[GroupId],
    asked: &BTreeSet<NodeId>,
    reach: Reach,
) -> Result<Removal, OpError> {
    let graph = graph_at(doc, at)?;
    let is_end = |node: NodeId| {
        graph.node(node).is_some_and(|node| {
            matches!(
                node.kind(),
                KindRef::GroupInput(_) | KindRef::GroupOutput(_)
            )
        })
    };
    let mut going: BTreeSet<NodeId> = asked
        .iter()
        .copied()
        .filter(|&node| !is_end(node))
        .collect();
    let removal = Removal {
        removed: going.len(),
        kept: asked.len() - going.len(),
    };
    if going.is_empty() {
        return Ok(removal);
    }
    if reach == Reach::WithInputs {
        let from = going.iter().copied().collect();
        take_upstream(graph, &mut going, from, is_end);
    }
    transaction(doc, "Remove nodes", |doc| {
        for node in going {
            doc.apply(Edit::within(at, Edit::RemoveNode(node)))?;
        }
        Ok(removal)
    })
}

/// Whether the document needs `node` of `graph`: its output or one of its pages.
fn is_needed(graph: &Graph, node: NodeId) -> bool {
    graph.node(node).is_some_and(|node| {
        matches!(
            node.kind(),
            KindRef::Static(kind) if matches!(kind.family, Family::Document | Family::Page)
        )
    })
}

#[cfg(test)]
mod tests;
