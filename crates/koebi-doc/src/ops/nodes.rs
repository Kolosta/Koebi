//! What the Node Graph editor does to nodes themselves, each as one step like any other
//! operation: their places ([`crate::Node::position`]), set where a user puts them or left to
//! the editor's automatic layout ([`place_nodes`]), removing them ([`remove_nodes`]), muting
//! them ([`mute_nodes`]), showing their unused sockets or hiding them ([`show_unused`]) and
//! showing their live previews or hiding them ([`show_previews`]).
//!
//! Each acts in the graph at an address (ADR 0036): the document's top graph for an empty one,
//! a node group's graph otherwise, its edits wrapped in the [`Edit::InGroup`] edits reaching it.

use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::Point;

use super::{Document, Edit, NodeId, OpError, delete, graph_at, page_stack, transaction};
use crate::graph::{Graph, GroupId, KindRef};
use crate::kind::Family;
use crate::transforms::placement;

/// What removing nodes did ([`remove_nodes`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Removal {
    /// How many of the nodes asked for went.
    pub removed: usize,
    /// How many stayed, which the document needs: its output, its pages and their stacks.
    pub kept: usize,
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

/// Removes `nodes`, nodes of the graph at `at`, as one step: the Node Graph's X. An object goes
/// as the Viewport deletes it ([`delete`]), with what only it uses; any other node goes alone,
/// its links with it, what fed it staying. The document's output, its pages and their stacks,
/// which the document needs, stay: pages have commands of their own, and a page without its
/// stack would hold no object. Inside a node group, its Group Input and Group Output stay, as
/// long as the group. A node listed twice, or gone with an object before it, counts once.
/// Nothing changes, and no step, when none goes.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
pub fn remove_nodes(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
) -> Result<Removal, OpError> {
    let graph = graph_at(doc, at)?;
    let mut asked = BTreeSet::new();
    for &node in nodes {
        graph.node(node).ok_or(OpError::NoNode(node))?;
        asked.insert(node);
    }
    if !at.is_empty() {
        return remove_inside(doc, at, &asked);
    }
    let stacks: BTreeSet<NodeId> = (graph.nodes())
        .filter_map(|page| page_stack(doc, page.id()))
        .collect();
    let (objects, others): (Vec<NodeId>, Vec<NodeId>) = asked
        .iter()
        .copied()
        .filter(|node| !stacks.contains(node) && !is_needed(graph, *node))
        .partition(|&node| placement(graph, node).is_some());
    let removed = objects.len() + others.len();
    let kept = asked.len() - removed;
    if removed == 0 {
        return Ok(Removal { removed, kept });
    }
    transaction(doc, "Remove nodes", |doc| {
        // Objects first, with what only they use; then what is left of the others.
        for object in objects {
            if doc.graph().node(object).is_some() {
                delete(doc, object)?;
            }
        }
        for node in others {
            if doc.graph().node(node).is_some() {
                doc.apply(Edit::RemoveNode(node))?;
            }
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

/// Shows the unused sockets of `nodes`, nodes of the graph at `at`, in the Node Graph editor,
/// or hides them, as one step (*Show Unused Sockets* or *Hide Unused Sockets*): the editor's
/// Ctrl+H ([ADR 0035]). Those already so are passed over, a node listed twice counting once.
/// How many changed; nothing changes, and no step, when none does.
///
/// # Errors
///
/// When a node of `nodes` is not in the graph at `at` ([`OpError::NoNode`]), a group of the
/// address is missing, or an edit fails; nothing changes then.
///
/// [ADR 0035]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0035-unused-sockets-per-node.md
pub fn show_unused(
    doc: &mut Document,
    at: &[GroupId],
    nodes: &[NodeId],
    is_shown: bool,
) -> Result<usize, OpError> {
    let graph = graph_at(doc, at)?;
    let mut changing = BTreeSet::new();
    for &node in nodes {
        let found = graph.node(node).ok_or(OpError::NoNode(node))?;
        if found.is_showing_unused != is_shown {
            changing.insert(node);
        }
    }
    if changing.is_empty() {
        return Ok(0);
    }
    let label = if is_shown {
        "Show Unused Sockets"
    } else {
        "Hide Unused Sockets"
    };
    transaction(doc, label, |doc| {
        for &node in &changing {
            doc.apply(Edit::within(at, Edit::ShowUnused { node, is_shown }))?;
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
/// Output, as one step ([`remove_nodes`]).
fn remove_inside(
    doc: &mut Document,
    at: &[GroupId],
    asked: &BTreeSet<NodeId>,
) -> Result<Removal, OpError> {
    let graph = graph_at(doc, at)?;
    let going: Vec<NodeId> = asked
        .iter()
        .copied()
        .filter(|&node| {
            graph.node(node).is_some_and(|node| {
                !matches!(
                    node.kind(),
                    KindRef::GroupInput(_) | KindRef::GroupOutput(_)
                )
            })
        })
        .collect();
    let removal = Removal {
        removed: going.len(),
        kept: asked.len() - going.len(),
    };
    if going.is_empty() {
        return Ok(removal);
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
mod tests {
    use koebi_geom::Vector;

    use super::*;
    use crate::graph::{GroupSocket, Interface, SocketRef};
    use crate::kinds::{document, float, path_object, transform_geometry};
    use crate::ops::{Shape, add_shape, duplicate, duplicate_linked, new_document};
    use crate::value::{Quantity, SocketType};

    #[test]
    fn placing_moves_each_node_in_one_step_and_nothing_twice() {
        let mut doc = Document::new();
        let [a, b] = [(); 2].map(|()| doc.add_node(float::KIND).unwrap());
        let steps = doc.undo_labels().count();
        let here = Some(Point::new(40.0, -12.0));
        assert_eq!(place_nodes(&mut doc, &[], &[(a, here), (b, None)]), Ok(1));
        assert_eq!(doc.graph().node(a).unwrap().position, here);
        assert_eq!(doc.graph().node(b).unwrap().position, None);
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Where they are already: no step.
        assert_eq!(place_nodes(&mut doc, &[], &[(a, here)]), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Back to the automatic layout, undone as one.
        assert_eq!(place_nodes(&mut doc, &[], &[(a, None)]), Ok(1));
        assert!(doc.undo());
        assert_eq!(doc.graph().node(a).unwrap().position, here);
    }

    #[test]
    fn a_missing_node_moves_none() {
        let mut doc = Document::new();
        let a = doc.add_node(float::KIND).unwrap();
        let steps = doc.undo_labels().count();
        let gone = NodeId(9_999);
        let here = Some(Point::new(1.0, 2.0));
        assert_eq!(
            place_nodes(&mut doc, &[], &[(a, here), (gone, None)]),
            Err(OpError::NoNode(gone))
        );
        assert_eq!(doc.graph().node(a).unwrap().position, None);
        assert_eq!(doc.undo_labels().count(), steps);
    }

    #[test]
    fn a_node_listed_twice_goes_where_its_last_entry_says() {
        let mut doc = Document::new();
        let a = doc.add_node(float::KIND).unwrap();
        let steps = doc.undo_labels().count();
        let here = Some(Point::new(3.0, 4.0));
        assert_eq!(place_nodes(&mut doc, &[], &[(a, here), (a, here)]), Ok(1));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Moved away, then back where it is: nothing moves, no step.
        let there = Some(Point::new(9.0, 9.0));
        assert_eq!(place_nodes(&mut doc, &[], &[(a, there), (a, here)]), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(doc.graph().node(a).unwrap().position, here);
    }

    #[test]
    fn copies_of_placed_nodes_are_left_to_the_layout() {
        let (mut doc, page) = new_document().unwrap();
        let square = add_shape(
            &mut doc,
            page.stack,
            Shape::Rectangle(Vector::new(4.0, 2.0)),
        )
        .unwrap();
        let here = Some(Point::new(5.0, 5.0));
        let placed: Vec<_> = doc.graph().nodes().map(|node| (node.id(), here)).collect();
        place_nodes(&mut doc, &[], &placed).unwrap();
        let copies = duplicate(&mut doc, &[square], Vector::new(10.0, 0.0)).unwrap();
        assert_eq!(copies.len(), 1);
        // The copy's object, geometry and paints go beside what they feed, not over the
        // originals, which stay where they were.
        let new: Vec<_> = (doc.graph().nodes())
            .filter(|node| placed.iter().all(|&(id, _)| id != node.id()))
            .map(|node| node.position)
            .collect();
        assert!(new.len() > 1, "{new:?}");
        assert!(new.iter().all(Option::is_none), "{new:?}");
        assert!(
            placed
                .iter()
                .all(|&(id, at)| doc.graph().node(id).unwrap().position == at)
        );
    }

    #[test]
    fn removing_takes_an_object_with_what_only_it_uses_and_keeps_what_the_document_needs() {
        let (mut doc, page) = new_document().unwrap();
        let square = add_shape(
            &mut doc,
            page.stack,
            Shape::Rectangle(Vector::new(4.0, 2.0)),
        )
        .unwrap();
        let number = doc.add_node(float::KIND).unwrap();
        let fed = doc.add_node(float::KIND).unwrap();
        doc.link(SocketRef::new(number, 0), SocketRef::new(fed, 0))
            .unwrap();
        let output = (doc.graph().nodes())
            .find(
                |node| matches!(node.kind(), KindRef::Static(kind) if kind.id == document::KIND.id),
            )
            .map(crate::Node::id)
            .unwrap();
        let paints = SocketRef::new(square, path_object::PAINTS.index());
        let paint = doc
            .graph()
            .link_of(doc.graph().links_into(paints)[0])
            .unwrap()
            .from
            .node;
        let count = doc.graph().node_count();
        let steps = doc.undo_labels().count();
        // The paint, gone with its square before its turn, counts once.
        let asked = [fed, square, output, page.page, page.stack, fed, paint];
        assert_eq!(
            remove_nodes(&mut doc, &[], &asked),
            Ok(Removal {
                removed: 3,
                kept: 3
            })
        );
        let graph = doc.graph();
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // The square with its paint; the number alone, what fed it staying.
        assert!(graph.node(square).is_none() && graph.node(paint).is_none());
        assert!(graph.node(fed).is_none());
        assert!(graph.node(number).is_some());
        assert!(graph.node(output).is_some() && graph.node(page.page).is_some());
        assert!(graph.node(page.stack).is_some());
        assert!(doc.undo());
        assert_eq!(doc.graph().node_count(), count);
        assert!(doc.graph().node(paint).is_some());
        assert_eq!(doc.graph().links_into(SocketRef::new(fed, 0)).len(), 1);
        // What the document needs alone: nothing goes, no step.
        let steps = doc.undo_labels().count();
        assert_eq!(
            remove_nodes(&mut doc, &[], &[output, page.page, page.stack]),
            Ok(Removal {
                removed: 0,
                kept: 3
            })
        );
        assert_eq!(doc.undo_labels().count(), steps);
        // A node that is not: nothing goes.
        let gone = NodeId(9_999);
        assert_eq!(
            remove_nodes(&mut doc, &[], &[number, gone]),
            Err(OpError::NoNode(gone))
        );
        assert!(doc.graph().node(number).is_some());
    }

    #[test]
    fn muting_passes_over_what_cannot_be_muted_and_what_already_is() {
        let (mut doc, page) = new_document().unwrap();
        let square = add_shape(
            &mut doc,
            page.stack,
            Shape::Rectangle(Vector::new(4.0, 2.0)),
        )
        .unwrap();
        let [first, second] = [(); 2].map(|()| {
            crate::ops::add_modifier(&mut doc, square, transform_geometry::KIND).unwrap()
        });
        let number = doc.add_node(float::KIND).unwrap();
        crate::ops::set_muted(&mut doc, second, true).unwrap();
        let steps = doc.undo_labels().count();
        // The object and the number cannot be muted; the second modifier already is.
        let asked = [first, second, square, number, first];
        assert_eq!(mute_nodes(&mut doc, &[], &asked, true), Ok(1));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        let is_muted = |doc: &Document, node| doc.graph().node(node).unwrap().is_muted();
        assert!(is_muted(&doc, first) && is_muted(&doc, second));
        assert!(!is_muted(&doc, square) && !is_muted(&doc, number));
        // Nothing to change: no step.
        assert_eq!(mute_nodes(&mut doc, &[], &asked, true), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(mute_nodes(&mut doc, &[], &[first, second], false), Ok(2));
        assert!(!is_muted(&doc, first) && !is_muted(&doc, second));
        assert!(doc.undo());
        assert!(is_muted(&doc, first) && is_muted(&doc, second));
        // A node that is not: nothing changes.
        let gone = NodeId(9_999);
        assert_eq!(
            mute_nodes(&mut doc, &[], &[first, gone], false),
            Err(OpError::NoNode(gone))
        );
        assert!(is_muted(&doc, first));
    }

    #[test]
    fn a_use_of_a_node_group_mutes_and_passes_its_input_of_each_output_s_type() {
        let (doc, _) = new_document().unwrap();
        let (graph, collections, swatches, setup) = doc.content();
        let mut graph = graph.clone();
        let socket = |name: &str| GroupSocket {
            name: name.into(),
            ty: SocketType::Float,
            quantity: Quantity::Scalar,
        };
        let interface = Interface {
            inputs: vec![socket("Amount")],
            outputs: vec![socket("Result")],
        };
        let group = graph.add_group("Scale", interface);
        let user = graph.use_group(group).unwrap();
        let mut doc = Document::restored(graph, collections.clone(), swatches.clone(), setup);
        assert_eq!(mute_nodes(&mut doc, &[], &[user], true), Ok(1));
        let node = doc.graph().node(user).unwrap();
        assert!(node.is_muted());
        assert_eq!(node.kind().muted_input(0), Some(0));
    }

    #[test]
    fn showing_unused_sockets_passes_over_the_nodes_already_showing_them_and_undoes() {
        let (mut doc, page) = new_document().unwrap();
        let number = doc.add_node(float::KIND).unwrap();
        show_unused(&mut doc, &[], &[page.page], true).unwrap();
        let steps = doc.undo_labels().count();
        let revision = doc.graph().node(number).unwrap().revision();
        let outline = doc.outline_revision();
        doc.mark_saved();
        // The page already shows them: one changes, in one step, and evaluates as it did.
        let asked = [number, page.page, number];
        assert_eq!(show_unused(&mut doc, &[], &asked, true), Ok(1));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(doc.undo_labels().last(), Some("Show Unused Sockets"));
        let is_shown = |doc: &Document, node| doc.graph().node(node).unwrap().is_showing_unused;
        assert!(is_shown(&doc, number) && is_shown(&doc, page.page));
        assert_eq!(doc.graph().node(number).unwrap().revision(), revision);
        // Kept by the document, which is unsaved then, and no row of the Outliner.
        assert!(doc.is_changed());
        assert_eq!(doc.outline_revision(), outline);
        // Nothing to change: no step.
        assert_eq!(show_unused(&mut doc, &[], &asked, true), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(show_unused(&mut doc, &[], &asked, false), Ok(2));
        assert_eq!(doc.undo_labels().last(), Some("Hide Unused Sockets"));
        assert!(!is_shown(&doc, number) && !is_shown(&doc, page.page));
        assert!(doc.undo());
        assert!(is_shown(&doc, number) && is_shown(&doc, page.page));
        assert!(doc.redo());
        assert!(!is_shown(&doc, number) && !is_shown(&doc, page.page));
        assert!(doc.undo());
        assert_eq!(doc.outline_revision(), outline);
        // A node that is not: nothing changes.
        let gone = NodeId(9_999);
        assert_eq!(
            show_unused(&mut doc, &[], &[number, gone], false),
            Err(OpError::NoNode(gone))
        );
        assert!(is_shown(&doc, number));
    }

    #[test]
    fn showing_previews_passes_over_the_nodes_with_nothing_to_picture_and_undoes() {
        let (mut doc, page) = new_document().unwrap();
        let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
        let square = add_shape(&mut doc, page.stack, shape).unwrap();
        let number = doc.add_node(float::KIND).unwrap();
        let shown = doc.add_node(crate::kinds::preview::KIND).unwrap();
        let steps = doc.undo_labels().count();
        let revision = doc.graph().node(square).unwrap().revision();
        let outline = doc.outline_revision();
        doc.mark_saved();
        let is_shown = |doc: &Document, node| doc.graph().node(node).unwrap().is_showing_preview;
        // A number and a Preview node have no picture to show: the square alone changes, in
        // one step.
        let asked = [number, shown, square, square];
        assert_eq!(show_previews(&mut doc, &[], &asked, true), Ok(1));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(doc.undo_labels().last(), Some("Show Previews"));
        assert!(is_shown(&doc, square));
        assert!(!is_shown(&doc, number) && !is_shown(&doc, shown));
        // It evaluates as it did, kept by the document, and no row of the Outliner.
        assert_eq!(doc.graph().node(square).unwrap().revision(), revision);
        assert!(doc.is_changed());
        assert_eq!(doc.outline_revision(), outline);
        // Nothing to change: no step.
        assert_eq!(show_previews(&mut doc, &[], &asked, true), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        assert_eq!(show_previews(&mut doc, &[], &asked, false), Ok(1));
        assert_eq!(doc.undo_labels().last(), Some("Hide Previews"));
        assert!(!is_shown(&doc, square));
        assert!(doc.undo());
        assert!(is_shown(&doc, square));
        assert!(doc.redo());
        assert!(!is_shown(&doc, square));
        // A copy shows the preview its original shows.
        assert!(doc.undo());
        let copy = duplicate(&mut doc, &[square], Vector::new(10.0, 0.0)).unwrap()[0].copy;
        assert!(is_shown(&doc, copy));
        // A node that is not: nothing changes.
        let gone = NodeId(9_999);
        assert_eq!(
            show_previews(&mut doc, &[], &[square, gone], false),
            Err(OpError::NoNode(gone))
        );
        assert!(is_shown(&doc, square));
    }

    #[test]
    fn inside_a_node_group_previews_are_shown_in_its_graph() {
        let (mut doc, _) = new_document().unwrap();
        let group = doc.add_group("Mine", Interface::default()).unwrap();
        let at = [group];
        let inner = doc
            .add_node_in(&at, KindRef::Static(transform_geometry::KIND))
            .unwrap();
        assert_eq!(show_previews(&mut doc, &at, &[inner], true), Ok(1));
        let graph = &doc.graph().group(group).unwrap().graph;
        assert!(graph.node(inner).unwrap().is_showing_preview);
        assert!(doc.undo());
        let graph = &doc.graph().group(group).unwrap().graph;
        assert!(!graph.node(inner).unwrap().is_showing_preview);
        // Not a node of its graph.
        assert_eq!(
            show_previews(&mut doc, &at, &[NodeId(9_999)], true),
            Err(OpError::NoNode(NodeId(9_999)))
        );
    }

    #[test]
    fn copies_show_the_unused_sockets_their_originals_show() {
        let (mut doc, page) = new_document().unwrap();
        let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
        let square = add_shape(&mut doc, page.stack, shape).unwrap();
        let paint = crate::ops::paints(&doc, square).next().unwrap();
        assert_eq!(show_unused(&mut doc, &[], &[square, paint], true), Ok(2));
        let is_shown = |doc: &Document, node| doc.graph().node(node).unwrap().is_showing_unused;
        // A copy, and an instance, made from the path object as another kind.
        let shift = Vector::new(10.0, 0.0);
        let copy = duplicate(&mut doc, &[square], shift).unwrap()[0].copy;
        let copied = crate::ops::paints(&doc, copy).next().unwrap();
        assert_ne!(copied, paint);
        assert!(is_shown(&doc, copy) && is_shown(&doc, copied));
        let instance = duplicate_linked(&mut doc, &[square], shift).unwrap()[0].copy;
        assert_ne!(instance, square);
        assert!(is_shown(&doc, instance));
    }
}
