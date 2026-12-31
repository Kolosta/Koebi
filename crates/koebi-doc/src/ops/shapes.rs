//! Shape nodes made paths: Edit mode edits points, which a rectangle, an ellipse or a polygon
//! node has none of. [`make_path`] puts a Path Data node of the same curves in its place, which
//! [`Session::edit_paths`](crate::Session::edit_paths) does on entering the mode.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::deleting::{forget, is_shown_object, take_upstream};
use super::{
    Document, Edit, Evaluator, Graph, KindRef, Link, NodeId, OpError, PlacedLink, Settings,
    SocketRef, check_path_object, path_of, transaction,
};
use crate::kinds::{ellipse, path_data, path_object, polygon, rectangle};
use crate::transforms::{is_kind, source};

const _: () = assert!(
    rectangle::GEOMETRY.index() == path_data::GEOMETRY.index()
        && ellipse::GEOMETRY.index() == path_data::GEOMETRY.index()
        && polygon::GEOMETRY.index() == path_data::GEOMETRY.index()
);

/// The rectangle, ellipse or polygon node making path object `object`'s geometry, with no
/// modifier between them: what [`make_path`] replaces. `None` for another object or another
/// geometry.
#[must_use]
pub fn shape_node_of(doc: &Document, object: NodeId) -> Option<NodeId> {
    let graph = doc.graph();
    if !is_kind(graph, object, path_object::KIND.id) {
        return None;
    }
    let is_shape = |node: NodeId| {
        [rectangle::KIND.id, ellipse::KIND.id, polygon::KIND.id]
            .iter()
            .any(|id| is_kind(graph, node, id))
    };
    // An invalid link, or one from a value passed through a shape, draws none of its geometry.
    source(graph, SocketRef::new(object, path_object::GEOMETRY.index()))
        .filter(|from| from.index == path_data::GEOMETRY.index() && is_shape(from.node))
        .map(|from| from.node)
}

/// Whether Edit mode has something to edit: a selected path object has a path ([`path_of`]), or
/// a shape node that entering the mode makes one ([`shape_node_of`]).
///
/// Allocates nothing.
#[must_use]
pub fn can_edit_paths(doc: &Document) -> bool {
    (doc.selection().objects().iter())
        .any(|&object| path_of(doc, object).is_some() || shape_node_of(doc, object).is_some())
}

/// Replaces the shape node making path object `object`'s geometry ([`shape_node_of`]) by a Path
/// Data node of the same curves, so that its points can be edited. The path node takes the
/// other's place in the Node Graph and every link of its geometry: what else reads the shape
/// reads the path. The shape node goes, with the nodes that fed only it, objects on a page left
/// out; it stays, its geometry unread, when something reads a value passed through it, as its
/// size. Returns whether it did: not, and no step, when no shape node makes the object's
/// geometry.
///
/// # Errors
///
/// When `object` is not a path object, or an edit fails.
pub fn make_path(
    doc: &mut Document,
    evaluator: &mut Evaluator,
    object: NodeId,
) -> Result<bool, OpError> {
    check_path_object(doc, object)?;
    let Some(shape) = shape_node_of(doc, object) else {
        return Ok(false);
    };
    let path = (evaluator.shape_path(doc, shape)).ok_or(OpError::WrongKind(shape))?;
    // The output of their geometry is the first of each kind of shape, as of a path.
    let geometry = path_data::GEOMETRY.index();
    let leaving = |graph: &Graph| -> Vec<Link> {
        let links = graph.links_of(shape).filter(|link| link.from.node == shape);
        links.copied().collect()
    };
    let is_going = (leaving(doc.graph()).iter()).all(|link| link.from.index == geometry);
    transaction(doc, "Make path", |doc| {
        let kind = path_data::KIND;
        let mut node = (doc.graph_mut()).new_node(KindRef::Static(kind), kind.name);
        node.settings = Settings::Path(Arc::new(path));
        let made = node.id();
        let old = doc.graph().node(shape).ok_or(OpError::NoNode(shape))?;
        // Beside it, where the editor lays it out, when it stays.
        node.position = old.position.filter(|_| is_going);
        node.is_showing_preview = old.is_showing_preview;
        node.is_hiding_unused = old.is_hiding_unused;
        // A name of its own, not its kind's.
        if matches!(old.kind(), KindRef::Static(kind) if old.name != kind.name) {
            node.name.clone_from(&old.name);
        }
        let muted = old.is_muted();
        doc.apply(Edit::AddNode(Box::new(node)))?;
        if muted {
            doc.apply(Edit::Mute { node: made, muted })?;
        }
        // Each link leaving it keeps its id, its place and its entry.
        for link in leaving(doc.graph()) {
            if link.from.index != geometry {
                continue;
            }
            let from = SocketRef::new(made, geometry);
            let moved = PlacedLink {
                link: Link { from, ..link },
                position: doc.graph().position_of(link.id).unwrap_or(usize::MAX),
                entry: doc.graph().merge_entry(link.id),
            };
            doc.apply(Edit::Unlink(link.id))?;
            doc.apply(Edit::Link(moved))?;
        }
        if !is_going {
            return Ok(true);
        }
        let graph = doc.graph();
        let mut doomed = BTreeSet::from([shape]);
        take_upstream(graph, &mut doomed, vec![shape], |node| {
            is_shown_object(graph, node)
        });
        forget(doc, &doomed)?;
        for node in doomed {
            doc.apply(Edit::RemoveNode(node))?;
        }
        Ok(true)
    })
}

#[cfg(test)]
mod tests {
    use koebi_geom::{Path, Spline, Vector};

    use super::*;
    use crate::kinds::{self, vector};
    use crate::ops::{self, Shape};
    use crate::value::{SocketValue, Value};

    /// What a case changes of a shape's node.
    type Change<'a> = &'a dyn Fn(&mut Document, NodeId);

    /// Links output 0 of `from` to input `index` of `to`.
    fn feed(doc: &mut Document, from: NodeId, to: NodeId, index: usize) {
        let (from, to) = (SocketRef::new(from, 0), SocketRef::new(to, index));
        ops::link_into(doc, &[], from, to, 0).expect("linked");
    }

    #[test]
    fn a_shape_made_a_path_draws_the_same_and_undo_brings_its_node_back() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let exact = |doc: &mut Document, object: NodeId| {
            let node = shape_node_of(doc, object).expect("an ellipse");
            ops::set_input(doc, node, ellipse::EXACT.index(), Value::Bool(true)).expect("exact");
        };
        let rounded = |doc: &mut Document, object: NodeId| {
            let node = shape_node_of(doc, object).expect("a rectangle");
            let radius = 4.0.into_value();
            ops::set_input(doc, node, rectangle::CORNER_RADIUS.index(), radius).expect("round");
        };
        let size = Vector::new(30.0, 20.0);
        let as_is = |_: &mut Document, _: NodeId| {};
        // Each shape, what changes of its node, and its points.
        let cases: [(Shape, Change<'_>, usize); 5] = [
            (Shape::Rectangle(size), &as_is, 4),
            (Shape::Rectangle(size), &rounded, 8),
            (Shape::Ellipse(size), &as_is, 4),
            (Shape::Ellipse(size), &exact, 8),
            (Shape::Triangle(12.0), &as_is, 3),
        ];
        for (shape, change, points) in cases {
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
            change(&mut doc, object);
            let mut evaluator = Evaluator::new();
            let drawn = evaluator.programs(&doc).to_vec();
            let before = doc.graph().clone();
            assert!(path_of(&doc, object).is_none());
            assert_eq!(make_path(&mut doc, &mut evaluator, object), Ok(true));
            let path = path_of(&doc, object).expect("a path");
            assert_eq!(path.subpaths[0].anchors.len(), points);
            assert_eq!(ops::customization(&doc, object), []);
            assert_eq!(evaluator.programs(&doc), drawn);
            // A path already: nothing to do, and no step.
            let steps = doc.undo_labels().count();
            assert_eq!(make_path(&mut doc, &mut evaluator, object), Ok(false));
            assert_eq!(doc.undo_labels().count(), steps);
            assert!(doc.undo());
            assert_eq!(*doc.graph(), before);
        }
    }

    #[test]
    fn the_path_takes_the_place_and_the_readers_of_the_shape_and_what_fed_only_it_goes() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let mut add = |shape: Shape| ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
        let [first, second, other] =
            [30.0, 20.0, 10.0].map(|side| add(Shape::Rectangle(Vector::new(side, side))));
        let [shape, unread, apart] =
            [first, second, other].map(|object| shape_node_of(&doc, object).expect("a rectangle"));
        // The second object shows the first's rectangle.
        feed(&mut doc, shape, second, path_object::GEOMETRY.index());
        assert_ne!(shape, unread);
        // One vector sizes it alone, another rounds it and another rectangle.
        let size = doc.add_node(vector::KIND).expect("a vector");
        ops::set_input(&mut doc, size, 0, Vector::new(8.0, 6.0).into_value()).expect("a size");
        feed(&mut doc, size, shape, rectangle::SIZE.index());
        let radius = doc.add_node(kinds::float::KIND).expect("a number");
        for node in [shape, apart] {
            feed(&mut doc, radius, node, rectangle::CORNER_RADIUS.index());
        }
        let position = Some(koebi_geom::Point::new(7.0, 9.0));
        doc.apply(Edit::Move {
            node: shape,
            position,
        })
        .expect("moved");
        let name = "Plate".to_owned();
        doc.apply(Edit::Rename { node: shape, name })
            .expect("renamed");

        let mut evaluator = Evaluator::new();
        let bounds = evaluator.geometry_bounds(&doc, second);
        assert_eq!(make_path(&mut doc, &mut evaluator, first), Ok(true));
        let made = ops::path_data_of(&doc, first).expect("a path node");
        assert_eq!(ops::path_data_of(&doc, second), Some(made));
        assert_eq!(evaluator.geometry_bounds(&doc, second), bounds);
        let graph = doc.graph();
        let node = graph.node(made).expect("the path node");
        assert_eq!((node.position, node.name.as_str()), (position, "Plate"));
        assert!(graph.node(shape).is_none() && graph.node(size).is_none());
        assert!(graph.node(radius).is_some() && graph.node(apart).is_some());
    }

    #[test]
    fn a_shape_whose_size_is_read_stays_without_its_geometry() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let mut add = |side: f64| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            ops::add_shape(&mut doc, page.stack, shape).expect("a shape")
        };
        let [object, sized] = [30.0, 20.0].map(&mut add);
        let [shape, reader] =
            [object, sized].map(|object| shape_node_of(&doc, object).expect("a rectangle"));
        let size = rectangle::SIZE.index();
        // The size passed through it, after its geometry.
        let (from, to) = (SocketRef::new(shape, 1), SocketRef::new(reader, size));
        ops::link_into(&mut doc, &[], from, to, 0).expect("linked");
        let mut evaluator = Evaluator::new();
        let bounds = evaluator.geometry_bounds(&doc, sized);
        assert_eq!(make_path(&mut doc, &mut evaluator, object), Ok(true));
        assert!(path_of(&doc, object).is_some());
        assert!(doc.graph().node(shape).is_some());
        assert_eq!(evaluator.geometry_bounds(&doc, sized), bounds);
        assert_eq!(evaluator.geometry_bounds(&doc, object), bounds);
    }

    #[test]
    fn a_muted_shape_stays_muted_and_draws_nothing_still() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let shape = Shape::Rectangle(Vector::new(30.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
        let node = shape_node_of(&doc, object).expect("a rectangle");
        doc.apply(Edit::Mute { node, muted: true }).expect("muted");
        doc.graph_mut()
            .node_mut(node)
            .expect("the node")
            .is_hiding_unused = true;
        let mut evaluator = Evaluator::new();
        let drawn = evaluator.programs(&doc).to_vec();
        assert_eq!(make_path(&mut doc, &mut evaluator, object), Ok(true));
        assert_eq!(evaluator.programs(&doc), drawn);
        let made = ops::path_data_of(&doc, object).expect("a path node");
        let made = doc.graph().node(made).expect("the path node");
        assert!(made.is_muted() && made.is_hiding_unused);
    }

    #[test]
    fn a_shape_whose_size_enters_the_geometry_draws_nothing_and_is_no_shape_of_the_object() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let shape = Shape::Rectangle(Vector::new(30.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
        let node = shape_node_of(&doc, object).expect("a rectangle");
        // Its size, a vector: the link stays, invalid.
        let to = SocketRef::new(object, path_object::GEOMETRY.index());
        ops::link_into(&mut doc, &[], SocketRef::new(node, 1), to, 0).expect("linked");
        let mut selection = crate::session::Selection::default();
        selection.select(object);
        doc.select(selection, "Select");
        assert_eq!(shape_node_of(&doc, object), None);
        assert!(!can_edit_paths(&doc));
        let before = doc.graph().clone();
        assert_eq!(
            make_path(&mut doc, &mut Evaluator::new(), object),
            Ok(false)
        );
        assert_eq!(*doc.graph(), before);
    }

    #[test]
    fn what_is_no_shape_alone_is_left_as_it_is() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let side = Vector::new(10.0, 10.0);
        let moved = ops::add_shape(&mut doc, page.stack, Shape::Rectangle(side)).expect("a shape");
        ops::add_modifier(&mut doc, moved, kinds::offset::KIND).expect("an offset");
        let path = Path {
            subpaths: vec![koebi_geom::Subpath {
                spline: Spline::Poly,
                ..Default::default()
            }],
        };
        let path = ops::add_shape(&mut doc, page.stack, Shape::Path(path)).expect("a path");
        let group = ops::group(&mut doc, &[moved]).expect("a group");
        let before = doc.graph().clone();
        let mut evaluator = Evaluator::new();
        for object in [moved, path] {
            assert_eq!(make_path(&mut doc, &mut evaluator, object), Ok(false));
        }
        assert_eq!(
            make_path(&mut doc, &mut evaluator, group),
            Err(OpError::WrongKind(group))
        );
        assert_eq!(*doc.graph(), before);
    }
}
