//! Grouping and ungrouping what only a file holds: groups defined inside groups.

use crate::graph::{Interface, KindRef, SocketRef};
use crate::kinds::{fill, path_object};
use crate::ops::{self, OpError, Shape};

#[test]
fn a_group_defining_groups_of_its_own_is_not_ungrouped() {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(koebi_geom::Vector::new(10.0, 10.0)),
    )
    .expect("a square");
    let graph = doc.graph();
    let paint = graph.links_into(SocketRef::new(object, path_object::PAINTS.index()))[0];
    let fill = graph.link_of(paint).expect("a link").from.node;
    assert_eq!(
        graph.node(fill).map(|node| node.kind().id()),
        Some(fill::KIND.id)
    );
    let user = ops::group_nodes(&mut doc, &[fill], "Fill").expect("grouped");
    let KindRef::Group { group: id, .. } = *doc.graph().node(user).expect("the use").kind() else {
        unreachable!("a use");
    };
    // As a file may hold it.
    (doc.graph_mut().group_mut(id).expect("the group").graph)
        .add_group("Inner", Interface::default());
    let before = doc.graph().clone();
    let steps = doc.undo_labels().count();
    assert_eq!(
        ops::ungroup_nodes(&mut doc, &[user]),
        Err(OpError::NestedGroups(id))
    );
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), steps);
}
