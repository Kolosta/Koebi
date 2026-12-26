//! Links as the Node Graph editor makes and moves them (#405): an output linked to an input at a
//! place among its links ([`link_into`]), a link's input end moved to another input or to
//! another place among its links ([`move_link`]), and links removed ([`remove_links`]), each one
//! step.
//!
//! - **A single input** takes one link: linking it, or moving a link into it, replaces the link
//!   it had. A multi-input (a Merge's layers, an object's paints) takes the link at the place
//!   asked, the others kept in their order.
//! - **A moved link** is the same link: its id, its output and, into a Merge, its entry (its
//!   blend, opacity and visibility) are kept.
//! - **Types and cycles** do not refuse a link (ADR 0028): one whose types do not connect, or
//!   that closes a cycle, is kept invalid, its input keeping its own value.
//! - **An input whose link goes** keeps its own value, as the graph holds it, unlike the property
//!   editors' unlinking ([`super::unlink_input`]), which keeps the value the link gave it.
//! - **Where:** each acts in the graph at an address (ADR 0036), the document's top graph for an
//!   empty one, its edits wrapped in the [`Edit::InGroup`] edits reaching it.

use super::{Document, Edit, OpError, graph_at, graph_mut_at, transaction};
use crate::edit::{EditError, PlacedLink};
use crate::graph::{Graph, GroupId, Link, LinkId, SocketRef};

/// Links output `from` to input `to` of the graph at `at` at `position` among the links of
/// `to` (past the last for any larger), as one step; the link of a single input is replaced.
/// Returns the link: the one already there, and no step, when a single input is linked from
/// `from` already.
///
/// # Errors
///
/// When a group of the address is missing, a node does not exist ([`OpError::NoNode`]), `from` is
/// no output of its node or `to` no input of its ([`OpError::WrongKind`]), or an edit fails;
/// nothing changes then.
pub fn link_into(
    doc: &mut Document,
    at: &[GroupId],
    from: SocketRef,
    to: SocketRef,
    position: usize,
) -> Result<LinkId, OpError> {
    let graph = graph_at(doc, at)?;
    let is_multi = check_ends(graph, from, to)?;
    let linked = graph.links_into(to);
    if !is_multi
        && let [id] = *linked
        && graph.link_of(id).is_some_and(|link| link.from == from)
    {
        return Ok(id);
    }
    let replaced: Vec<LinkId> = if is_multi {
        Vec::new()
    } else {
        linked.to_vec()
    };
    let id = graph_mut_at(doc, at)?.new_link_id();
    transaction(doc, "Link", |doc| {
        for old in replaced {
            doc.apply(Edit::within(at, Edit::Unlink(old)))?;
        }
        let link = Edit::Link(PlacedLink {
            link: Link { id, from, to },
            position,
            entry: None,
        });
        doc.apply(Edit::within(at, link))?;
        Ok(id)
    })
}

/// Moves the input end of `link`, a link of the graph at `at`, to input `to`, at `position`
/// among the links `to` has without it (past the last for any larger), as one step: its
/// output, its id and its Merge entry are kept, and the link of a single input is replaced.
/// Returns whether it moved: not, and no step, when it ends there already.
///
/// # Errors
///
/// When a group of the address is missing, the link does not exist ([`EditError::NoLink`]), a
/// node does not exist ([`OpError::NoNode`]), the link's output is no longer one of its node's or
/// `to` no input of its ([`OpError::WrongKind`]), or an edit fails; nothing changes then.
pub fn move_link(
    doc: &mut Document,
    at: &[GroupId],
    link: LinkId,
    to: SocketRef,
    position: usize,
) -> Result<bool, OpError> {
    let graph = graph_at(doc, at)?;
    let held = *graph.link_of(link).ok_or(EditError::NoLink(link))?;
    let is_multi = check_ends(graph, held.from, to)?;
    let linked = graph.links_into(to);
    if held.to == to {
        // Its place once it is gone, and the one it would take.
        let at = graph.position_of(link).ok_or(EditError::NoLink(link))?;
        if position.min(linked.len() - 1) == at {
            return Ok(false);
        }
    }
    let replaced: Vec<LinkId> = if is_multi {
        Vec::new()
    } else {
        linked.iter().copied().filter(|&id| id != link).collect()
    };
    let entry = graph.merge_entry(link);
    transaction(doc, "Move link", |doc| {
        doc.apply(Edit::within(at, Edit::Unlink(link)))?;
        for old in replaced {
            doc.apply(Edit::within(at, Edit::Unlink(old)))?;
        }
        let moved = Edit::Link(PlacedLink {
            link: Link { to, ..held },
            position,
            entry,
        });
        doc.apply(Edit::within(at, moved))?;
        Ok(true)
    })
}

/// Removes the links of `links` that exist in the graph at `at`, each once, as one step. Returns
/// how many went: none, and no step, when none exists.
///
/// # Errors
///
/// When a group of the address is missing, or an edit fails; nothing changes then.
pub fn remove_links(
    doc: &mut Document,
    at: &[GroupId],
    links: &[LinkId],
) -> Result<usize, OpError> {
    let graph = graph_at(doc, at)?;
    let mut going: Vec<LinkId> = links
        .iter()
        .copied()
        .filter(|&id| graph.link_of(id).is_some())
        .collect();
    going.sort_unstable();
    going.dedup();
    if going.is_empty() {
        return Ok(0);
    }
    transaction(doc, "Remove links", |doc| {
        for &id in &going {
            doc.apply(Edit::within(at, Edit::Unlink(id)))?;
        }
        Ok(going.len())
    })
}

/// Checks that `from` is an output of its node and `to` an input of its, in `graph`. Returns
/// whether `to` takes several links.
fn check_ends(graph: &Graph, from: SocketRef, to: SocketRef) -> Result<bool, OpError> {
    let source = graph.node(from.node).ok_or(OpError::NoNode(from.node))?;
    if source.kind().output(from.index).is_none() {
        return Err(OpError::WrongKind(from.node));
    }
    let target = graph.node(to.node).ok_or(OpError::NoNode(to.node))?;
    let (_, is_multi) = target
        .kind()
        .input(to.index)
        .ok_or(OpError::WrongKind(to.node))?;
    Ok(is_multi)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::graph::{MergeEntry, NodeId, Settings};
    use crate::kinds::{float, merge};
    use crate::value::BlendMode;

    /// A document with three numbers and two Merges.
    fn document() -> (Document, [NodeId; 3], [NodeId; 2]) {
        let mut doc = Document::new();
        let numbers = [(); 3].map(|()| doc.add_node(float::KIND).unwrap());
        let merges = [(); 2].map(|()| doc.add_node(merge::KIND).unwrap());
        (doc, numbers, merges)
    }

    fn output(node: NodeId) -> SocketRef {
        SocketRef::new(node, 0)
    }

    fn layers(node: NodeId) -> SocketRef {
        SocketRef::new(node, merge::LAYERS.index())
    }

    /// The outputs whose links enter `to`, in order.
    fn sources(doc: &Document, to: SocketRef) -> Vec<NodeId> {
        let graph = doc.graph();
        let links = graph.links_into(to).iter();
        links
            .map(|&id| graph.link_of(id).unwrap().from.node)
            .collect()
    }

    #[test]
    fn a_multi_input_takes_a_link_at_its_place_and_a_single_one_replaces_its_own() {
        let (mut doc, [a, b, c], [merge, _]) = document();
        let steps = doc.undo_labels().count();
        link_into(&mut doc, &[], output(a), layers(merge), 0).unwrap();
        link_into(&mut doc, &[], output(b), layers(merge), usize::MAX).unwrap();
        link_into(&mut doc, &[], output(c), layers(merge), 1).unwrap();
        assert_eq!(sources(&doc, layers(merge)), [a, c, b]);
        assert_eq!(doc.undo_labels().count(), steps + 3);
        // A number's single input: its link replaced, one step undone as one.
        let value = SocketRef::new(c, float::VALUE.index());
        let first = link_into(&mut doc, &[], output(a), value, 0).unwrap();
        let second = link_into(&mut doc, &[], output(b), value, 0).unwrap();
        assert_ne!(first, second);
        assert_eq!(sources(&doc, value), [b]);
        // Linked from there already: the same link, no step.
        assert_eq!(link_into(&mut doc, &[], output(b), value, 3), Ok(second));
        assert_eq!(doc.undo_labels().count(), steps + 5);
        assert!(doc.undo());
        assert_eq!(sources(&doc, value), [a]);
        assert_eq!(doc.graph().links_into(value), [first]);
    }

    #[test]
    fn a_moved_link_keeps_its_id_and_entry_and_replaces_a_single_input_s_link() {
        let (mut doc, [a, b, c], [merge, other]) = document();
        let ids =
            [a, b, c].map(|node| link_into(&mut doc, &[], output(node), layers(merge), 9).unwrap());
        let entry = MergeEntry {
            blend: BlendMode::Multiply,
            opacity: 0.5,
            visible: false,
        };
        let settings = Settings::Merge(BTreeMap::from([(ids[0], entry)]));
        doc.apply(Edit::SetSettings {
            node: merge,
            settings: Box::new(settings),
        })
        .unwrap();
        // Last among the others: [b, c, a], the same link.
        assert_eq!(move_link(&mut doc, &[], ids[0], layers(merge), 2), Ok(true));
        assert_eq!(sources(&doc, layers(merge)), [b, c, a]);
        assert_eq!(doc.graph().links_into(layers(merge))[2], ids[0]);
        assert_eq!(doc.graph().merge_entry(ids[0]), Some(entry));
        // Where it is: nothing, no step.
        let steps = doc.undo_labels().count();
        assert_eq!(
            move_link(&mut doc, &[], ids[0], layers(merge), 7),
            Ok(false)
        );
        assert_eq!(doc.undo_labels().count(), steps);
        // Into another Merge, its entry with it; undone, back at its place.
        assert_eq!(move_link(&mut doc, &[], ids[0], layers(other), 0), Ok(true));
        assert_eq!(sources(&doc, layers(other)), [a]);
        assert_eq!(doc.graph().merge_entry(ids[0]), Some(entry));
        assert!(doc.undo());
        assert_eq!(sources(&doc, layers(merge)), [b, c, a]);
        assert_eq!(doc.graph().merge_entry(ids[0]), Some(entry));
        // Into a single input linked already: its link replaced.
        let value = SocketRef::new(a, float::VALUE.index());
        let old = link_into(&mut doc, &[], output(c), value, 0).unwrap();
        assert_eq!(move_link(&mut doc, &[], ids[1], value, 0), Ok(true));
        assert_eq!(doc.graph().links_into(value), [ids[1]]);
        assert!(doc.graph().link_of(old).is_none());
        assert!(doc.undo());
        assert_eq!(doc.graph().links_into(value), [old]);
        assert_eq!(sources(&doc, layers(merge)), [b, c, a]);
    }

    #[test]
    fn links_go_once_in_one_step_and_wrong_ends_change_nothing() {
        let (mut doc, [a, b, _], [merge, _]) = document();
        let ids =
            [a, b].map(|node| link_into(&mut doc, &[], output(node), layers(merge), 9).unwrap());
        let steps = doc.undo_labels().count();
        assert_eq!(
            remove_links(&mut doc, &[], &[ids[1], ids[0], ids[1]]),
            Ok(2)
        );
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(remove_links(&mut doc, &[], &ids), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert!(doc.undo());
        assert_eq!(sources(&doc, layers(merge)), [a, b]);
        // An output that is not, an input that is not, a node that is not.
        let missing = NodeId(999);
        let value = SocketRef::new(a, float::VALUE.index());
        assert_eq!(
            link_into(&mut doc, &[], SocketRef::new(a, 1), layers(merge), 0),
            Err(OpError::WrongKind(a))
        );
        assert_eq!(
            link_into(&mut doc, &[], output(b), SocketRef::new(merge, 4), 0),
            Err(OpError::WrongKind(merge))
        );
        assert_eq!(
            move_link(&mut doc, &[], ids[0], SocketRef::new(missing, 0), 0),
            Err(OpError::NoNode(missing))
        );
        assert_eq!(
            move_link(&mut doc, &[], LinkId(999), value, 0),
            Err(OpError::Edit(EditError::NoLink(LinkId(999))))
        );
        // The removal undone, nothing done since.
        assert_eq!(doc.undo_labels().count(), steps);
    }
}
