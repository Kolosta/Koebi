//! The Node Graph's operations on nodes: placing, removing, muting, showing.

use std::collections::BTreeSet;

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

/// The nodes that feed `node` of `doc`'s graph, each once.
fn sources_of(doc: &Document, node: NodeId) -> BTreeSet<NodeId> {
    (doc.graph().links_of(node))
        .filter(|link| link.to.node == node)
        .map(|link| link.from.node)
        .collect()
}

/// A square on a new page, and a number feeding another: the document, its page, the square,
/// its paint, the number and the node it feeds.
fn square_and_numbers() -> (Document, crate::ops::NewPage, [NodeId; 4]) {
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
    let paints = SocketRef::new(square, path_object::PAINTS.index());
    let paint = doc
        .graph()
        .link_of(doc.graph().links_into(paints)[0])
        .unwrap()
        .from
        .node;
    (doc, page, [square, paint, number, fed])
}

/// The document's output node.
fn output_of(doc: &Document) -> NodeId {
    (doc.graph().nodes())
        .find(|node| matches!(node.kind(), KindRef::Static(kind) if kind.id == document::KIND.id))
        .map(crate::Node::id)
        .unwrap()
}

// Issue #516: the Node Graph's X removed what fed an object with it.
#[test]
fn removing_alone_leaves_what_fed_the_nodes_and_keeps_what_the_document_needs() {
    let (mut doc, page, [square, paint, number, fed]) = square_and_numbers();
    let output = output_of(&doc);
    let fed_square = sources_of(&doc, square);
    assert!(
        fed_square.contains(&paint) && fed_square.len() > 1,
        "{fed_square:?}"
    );
    let count = doc.graph().node_count();
    let steps = doc.undo_labels().count();
    let asked = [fed, square, output, page.page, page.stack, fed];
    assert_eq!(
        remove_nodes(&mut doc, &[], &asked, Reach::Alone),
        Ok(Removal {
            removed: 2,
            kept: 3
        })
    );
    let graph = doc.graph();
    assert_eq!(doc.undo_labels().count(), steps + 1);
    // The square alone: its geometry, its paint and its transform stay, unlinked from it.
    assert!(graph.node(square).is_none());
    assert!(
        fed_square.iter().all(|&node| graph.node(node).is_some()),
        "{fed_square:?}"
    );
    assert_eq!(
        graph
            .links_of(paint)
            .filter(|link| link.from.node == paint)
            .count(),
        0
    );
    // The number it fed alone too, the number staying.
    assert!(graph.node(fed).is_none() && graph.node(number).is_some());
    assert!(graph.node(output).is_some() && graph.node(page.page).is_some());
    assert!(graph.node(page.stack).is_some());
    assert_eq!(graph.node_count(), count - 2);
    // Undone in one step, links included.
    assert!(doc.undo());
    assert_eq!(doc.graph().node_count(), count);
    assert_eq!(sources_of(&doc, square), fed_square);
    assert_eq!(doc.graph().links_into(SocketRef::new(fed, 0)).len(), 1);
    // What the document needs alone: nothing goes, no step.
    let steps = doc.undo_labels().count();
    for reach in [Reach::Alone, Reach::WithInputs] {
        assert_eq!(
            remove_nodes(&mut doc, &[], &[output, page.page, page.stack], reach),
            Ok(Removal {
                removed: 0,
                kept: 3
            })
        );
    }
    assert_eq!(doc.undo_labels().count(), steps);
    // A node that is not: nothing goes.
    let gone = NodeId(9_999);
    assert_eq!(
        remove_nodes(&mut doc, &[], &[number, gone], Reach::Alone),
        Err(OpError::NoNode(gone))
    );
    assert!(doc.graph().node(number).is_some());
}

#[test]
fn removing_with_inputs_takes_what_only_the_nodes_use() {
    let (mut doc, _, [square, paint, number, fed]) = square_and_numbers();
    let fed_square = sources_of(&doc, square);
    // A number feeding one that goes and another one: it stays.
    let shared = doc.add_node(float::KIND).unwrap();
    let other = doc.add_node(float::KIND).unwrap();
    doc.link(SocketRef::new(shared, 0), SocketRef::new(number, 0))
        .unwrap();
    doc.link(SocketRef::new(shared, 0), SocketRef::new(other, 0))
        .unwrap();
    // An instance of the square: deleted with its inputs, the square it shows stays.
    let instance = duplicate_linked(&mut doc, &[square], Vector::new(10.0, 0.0)).unwrap()[0].copy;
    let count = doc.graph().node_count();
    let steps = doc.undo_labels().count();
    assert_eq!(
        remove_nodes(&mut doc, &[], &[instance, fed], Reach::WithInputs),
        Ok(Removal {
            removed: 2,
            kept: 0
        })
    );
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let graph = doc.graph();
    assert!(graph.node(instance).is_none() && graph.node(square).is_some());
    assert!(graph.node(paint).is_some());
    // The number fed only the node removed; the shared one feeds another.
    assert!(graph.node(fed).is_none() && graph.node(number).is_none());
    assert!(graph.node(shared).is_some() && graph.node(other).is_some());
    // The square with what only it used; the paint, gone with it before its turn, counts once.
    assert_eq!(
        remove_nodes(&mut doc, &[], &[paint, square, paint], Reach::WithInputs),
        Ok(Removal {
            removed: 2,
            kept: 0
        })
    );
    assert!(
        fed_square
            .iter()
            .all(|&node| doc.graph().node(node).is_none()),
        "{fed_square:?}"
    );
    assert!(doc.undo() && doc.undo());
    assert_eq!(doc.graph().node_count(), count);
    assert_eq!(sources_of(&doc, square), fed_square);
}

#[test]
fn an_object_removed_alone_leaves_its_children_where_they_are_and_its_collections() {
    let (mut doc, page) = new_document().unwrap();
    let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
    let parent = add_shape(&mut doc, page.stack, shape.clone()).unwrap();
    let child = add_shape(&mut doc, page.stack, shape).unwrap();
    let placed = koebi_geom::Transform {
        location: Vector::new(30.0, 5.0),
        rotation: 0.5,
        scale: Vector::new(2.0, 1.0),
    };
    crate::ops::set_transform(&mut doc, parent, placed).unwrap();
    crate::ops::parent(&mut doc, child, parent).unwrap();
    let collection = crate::ops::add_collection(&mut doc, "Both", None).unwrap();
    for object in [parent, child] {
        crate::ops::link_to_collection(&mut doc, collection, object).unwrap();
    }
    let world = transforms::world(doc.graph(), child);
    assert_eq!(
        remove_nodes(&mut doc, &[], &[parent], Reach::Alone),
        Ok(Removal {
            removed: 1,
            kept: 0
        })
    );
    // The child keeps its place, its parent cleared; the collection forgets the parent.
    assert_eq!(transforms::world(doc.graph(), child), world);
    assert_eq!(transforms::parent(doc.graph(), child), None);
    let members = &doc.collections().get(collection).unwrap().members;
    assert!(!members.contains(&parent) && members.contains(&child));
}

/// Two squares on a new page: the document, the page's stack and the squares.
fn two_squares() -> (Document, NodeId, [NodeId; 2]) {
    let (mut doc, page) = new_document().unwrap();
    let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
    let first = add_shape(&mut doc, page.stack, shape.clone()).unwrap();
    let second = add_shape(&mut doc, page.stack, shape).unwrap();
    (doc, page.stack, [first, second])
}

#[test]
fn removing_a_host_and_what_it_clips_alone_drops_the_emptied_clip_stack() {
    // Whichever was made first (issue #516's review): the host, or what it clips.
    for host_first in [true, false] {
        let (mut doc, _, [first, second]) = two_squares();
        let (host, inner) = if host_first {
            (first, second)
        } else {
            (second, first)
        };
        crate::ops::clip_inside(&mut doc, &[inner], host).unwrap();
        let clips = crate::ops::clip_stack(&doc, host).expect("its clip stack");
        assert_eq!(
            remove_nodes(&mut doc, &[], &[host, inner], Reach::Alone),
            Ok(Removal {
                removed: 2,
                kept: 0
            })
        );
        let graph = doc.graph();
        assert!(graph.node(host).is_none() && graph.node(inner).is_none());
        assert!(graph.node(clips).is_none(), "host first: {host_first}");
    }
}

#[test]
fn an_object_removed_alone_leaves_the_masks_it_lay_among() {
    let (mut doc, _, [mask, target]) = two_squares();
    crate::ops::use_as_mask(&mut doc, &[mask], target).unwrap();
    let (_, coverage) = crate::ops::masks(&doc, target).next().expect("a mask");
    let steps = doc.undo_labels().count();
    assert_eq!(
        remove_nodes(&mut doc, &[], &[mask], Reach::Alone),
        Ok(Removal {
            removed: 1,
            kept: 0
        })
    );
    // Its coverage, how it lay among the target's masks, with it; the target stays.
    let graph = doc.graph();
    assert!(graph.node(mask).is_none() && graph.node(coverage).is_none());
    assert!(graph.node(target).is_some());
    assert_eq!(crate::ops::masks(&doc, target).count(), 0);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert!(doc.undo());
    assert_eq!(crate::ops::masks(&doc, target).count(), 1);
}

#[test]
fn removing_with_inputs_keeps_the_objects_on_a_page_and_takes_those_kept_aside() {
    // A mask's coverage: the object masking through it stays, on its page.
    let (mut doc, _, [mask, target]) = two_squares();
    crate::ops::use_as_mask(&mut doc, &[mask], target).unwrap();
    let (_, coverage) = crate::ops::masks(&doc, target).next().expect("a mask");
    assert_eq!(
        remove_nodes(&mut doc, &[], &[coverage], Reach::WithInputs),
        Ok(Removal {
            removed: 1,
            kept: 0
        })
    );
    assert!(doc.graph().node(coverage).is_none() && doc.graph().node(mask).is_some());
    // An object kept aside in no page, in a Merge: it goes with it, and leaves its collection.
    let merge = doc.add_node(crate::kinds::merge::KIND).unwrap();
    let aside = doc.add_node(path_object::KIND).unwrap();
    let layer = placement(doc.graph(), aside).unwrap().layer;
    let into = SocketRef::new(merge, crate::kinds::merge::LAYERS.index());
    doc.link(SocketRef::new(aside, layer), into).unwrap();
    let collection = crate::ops::add_collection(&mut doc, "Aside", None).unwrap();
    crate::ops::link_to_collection(&mut doc, collection, aside).unwrap();
    assert_eq!(
        remove_nodes(&mut doc, &[], &[merge], Reach::WithInputs),
        Ok(Removal {
            removed: 1,
            kept: 0
        })
    );
    assert!(doc.graph().node(merge).is_none() && doc.graph().node(aside).is_none());
    let members = &doc.collections().get(collection).unwrap().members;
    assert!(!members.contains(&aside));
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
    let [first, second] = [(); 2]
        .map(|()| crate::ops::add_modifier(&mut doc, square, transform_geometry::KIND).unwrap());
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
fn hiding_unused_sockets_passes_over_the_nodes_already_hiding_them_and_undoes() {
    let (mut doc, page) = new_document().unwrap();
    let number = doc.add_node(float::KIND).unwrap();
    let is_hidden = |doc: &Document, node| doc.graph().node(node).unwrap().is_hiding_unused;
    // A new node, and those an operation builds, show every socket.
    assert!(!is_hidden(&doc, number) && !is_hidden(&doc, page.page));
    hide_unused(&mut doc, &[], &[page.page], true).unwrap();
    let steps = doc.undo_labels().count();
    let revision = doc.graph().node(number).unwrap().revision();
    let outline = doc.outline_revision();
    doc.mark_saved();
    // The page already hides them: one changes, in one step, and evaluates as it did.
    let asked = [number, page.page, number];
    assert_eq!(hide_unused(&mut doc, &[], &asked, true), Ok(1));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(doc.undo_labels().last(), Some("Hide Unused Sockets"));
    assert!(is_hidden(&doc, number) && is_hidden(&doc, page.page));
    assert_eq!(doc.graph().node(number).unwrap().revision(), revision);
    // Kept by the document, which is unsaved then, and no row of the Outliner.
    assert!(doc.is_changed());
    assert_eq!(doc.outline_revision(), outline);
    // Nothing to change: no step.
    assert_eq!(hide_unused(&mut doc, &[], &asked, true), Ok(0));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(hide_unused(&mut doc, &[], &asked, false), Ok(2));
    assert_eq!(doc.undo_labels().last(), Some("Show Unused Sockets"));
    assert!(!is_hidden(&doc, number) && !is_hidden(&doc, page.page));
    assert!(doc.undo());
    assert!(is_hidden(&doc, number) && is_hidden(&doc, page.page));
    assert!(doc.redo());
    assert!(!is_hidden(&doc, number) && !is_hidden(&doc, page.page));
    assert!(doc.undo());
    assert_eq!(doc.outline_revision(), outline);
    // A node that is not: nothing changes.
    let gone = NodeId(9_999);
    assert_eq!(
        hide_unused(&mut doc, &[], &[number, gone], false),
        Err(OpError::NoNode(gone))
    );
    assert!(is_hidden(&doc, number));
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
fn copies_hide_the_unused_sockets_their_originals_hide() {
    let (mut doc, page) = new_document().unwrap();
    let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
    let square = add_shape(&mut doc, page.stack, shape).unwrap();
    let paint = crate::ops::paints(&doc, square).next().unwrap();
    assert_eq!(hide_unused(&mut doc, &[], &[square, paint], true), Ok(2));
    let is_hidden = |doc: &Document, node| doc.graph().node(node).unwrap().is_hiding_unused;
    // A copy, and an instance, made from the path object as another kind.
    let shift = Vector::new(10.0, 0.0);
    let copy = duplicate(&mut doc, &[square], shift).unwrap()[0].copy;
    let copied = crate::ops::paints(&doc, copy).next().unwrap();
    assert_ne!(copied, paint);
    assert!(is_hidden(&doc, copy) && is_hidden(&doc, copied));
    let instance = duplicate_linked(&mut doc, &[square], shift).unwrap()[0].copy;
    assert_ne!(instance, square);
    assert!(is_hidden(&doc, instance));
}
