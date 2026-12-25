//! The nodes' places in the Node Graph editor ([`crate::Node::position`]): set where a user
//! puts them, or left to the editor's automatic layout, as one step like any other operation.

use std::collections::BTreeMap;

use koebi_geom::Point;

use super::{Document, Edit, NodeId, OpError, transaction};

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

#[cfg(test)]
mod tests {
    use koebi_geom::Vector;

    use super::*;
    use crate::kinds::float;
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
}
