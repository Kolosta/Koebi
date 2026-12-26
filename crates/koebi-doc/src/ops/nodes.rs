//! What the Node Graph editor does to nodes themselves, each as one step like any other
//! operation: their places ([`crate::Node::position`]), set where a user puts them or left to
//! the editor's automatic layout ([`place_nodes`]), and removing them ([`remove_nodes`]).

use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::Point;

use super::{Document, Edit, NodeId, OpError, delete, page_stack, transaction};
use crate::graph::{Graph, KindRef};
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

/// Puts each node of `places`, nodes of the top level of the document's graph, where it says,
/// `None` leaving it to the editor's automatic layout, as one step: moving nodes in the editor.
/// A node listed twice goes where its last entry says; a place is finite. Returns how many
/// moved: none when each is there already, and no step then.
///
/// # Errors
///
/// When a node of `places` is not in the document's graph ([`OpError::NoNode`]); nothing moves
/// then.
pub fn place_nodes(
    doc: &mut Document,
    places: &[(NodeId, Option<Point>)],
) -> Result<usize, OpError> {
    debug_assert!(
        places
            .iter()
            .all(|(_, at)| at.is_none_or(|at| at.x.is_finite() && at.y.is_finite())),
        "places are finite"
    );
    // Each node once, where its last entry puts it, and only those it moves.
    let mut moves = BTreeMap::new();
    for &(node, position) in places {
        doc.graph().node(node).ok_or(OpError::NoNode(node))?;
        moves.insert(node, position);
    }
    moves.retain(|&node, position| {
        doc.graph()
            .node(node)
            .is_some_and(|held| held.position != *position)
    });
    if moves.is_empty() {
        return Ok(0);
    }
    transaction(doc, "Move Nodes", |doc| {
        for (&node, &position) in &moves {
            doc.apply(Edit::Move { node, position })?;
        }
        Ok(moves.len())
    })
}

/// Removes `nodes`, nodes of the top level of the document's graph, as one step: the Node
/// Graph's X. An object goes as the Viewport deletes it ([`delete`]), with what only it uses;
/// any other node goes alone, its links with it, what fed it staying. The document's output,
/// its pages and their stacks, which the document needs, stay: pages have commands of their own,
/// and a page without its stack would hold no object. A node listed twice, or gone with an
/// object before it, counts once. Nothing changes, and no step, when none goes.
///
/// # Errors
///
/// When a node of `nodes` is not in the document's graph ([`OpError::NoNode`]), or an edit
/// fails; nothing changes then.
pub fn remove_nodes(doc: &mut Document, nodes: &[NodeId]) -> Result<Removal, OpError> {
    let graph = doc.graph();
    let mut asked = BTreeSet::new();
    for &node in nodes {
        graph.node(node).ok_or(OpError::NoNode(node))?;
        asked.insert(node);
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
    use crate::graph::SocketRef;
    use crate::kinds::{document, float, path_object};
    use crate::ops::{Shape, add_shape, duplicate, new_document};

    #[test]
    fn placing_moves_each_node_in_one_step_and_nothing_twice() {
        let mut doc = Document::new();
        let [a, b] = [(); 2].map(|()| doc.add_node(float::KIND).unwrap());
        let steps = doc.undo_labels().count();
        let here = Some(Point::new(40.0, -12.0));
        assert_eq!(place_nodes(&mut doc, &[(a, here), (b, None)]), Ok(1));
        assert_eq!(doc.graph().node(a).unwrap().position, here);
        assert_eq!(doc.graph().node(b).unwrap().position, None);
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Where they are already: no step.
        assert_eq!(place_nodes(&mut doc, &[(a, here)]), Ok(0));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Back to the automatic layout, undone as one.
        assert_eq!(place_nodes(&mut doc, &[(a, None)]), Ok(1));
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
            place_nodes(&mut doc, &[(a, here), (gone, None)]),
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
        assert_eq!(place_nodes(&mut doc, &[(a, here), (a, here)]), Ok(1));
        assert_eq!(doc.undo_labels().count(), steps + 1);
        // Moved away, then back where it is: nothing moves, no step.
        let there = Some(Point::new(9.0, 9.0));
        assert_eq!(place_nodes(&mut doc, &[(a, there), (a, here)]), Ok(0));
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
        place_nodes(&mut doc, &placed).unwrap();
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
            remove_nodes(&mut doc, &asked),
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
            remove_nodes(&mut doc, &[output, page.page, page.stack]),
            Ok(Removal {
                removed: 0,
                kept: 3
            })
        );
        assert_eq!(doc.undo_labels().count(), steps);
        // A node that is not: nothing goes.
        let gone = NodeId(9_999);
        assert_eq!(
            remove_nodes(&mut doc, &[number, gone]),
            Err(OpError::NoNode(gone))
        );
        assert!(doc.graph().node(number).is_some());
    }
}
