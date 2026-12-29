//! Edits and object inputs: deleting keeps an object set aside while something else refers to
//! it, and takes it along when only what goes did; Make Single keeps what refers to the
//! instance, and its copies refer to the copies of the objects they refer to.

use koebi_doc::kinds::{merge, path_data, path_object};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{Document, Edit, NodeId, ObjectSpace, SocketRef, transforms};
use koebi_geom::{Path, Vector};

use super::{info_of, rectangle, refer, source};

/// The id of the kind of `node`.
fn kind_of(doc: &Document, node: NodeId) -> Option<&str> {
    doc.graph().node(node).map(|node| node.kind().id())
}

/// Takes `object` out of the stack it lies in: set aside, in no page, to feed others.
fn set_aside(doc: &mut Document, object: NodeId) {
    let graph = doc.graph();
    let layer = SocketRef::new(object, path_object::LAYER.index());
    let link = graph
        .links_from(layer)
        .find(|link| kind_of(doc, link.to.node) == Some(merge::KIND.id))
        .expect("in a stack")
        .id;
    doc.apply(Edit::Unlink(link)).expect("unlinked");
    assert_eq!(transforms::page_of(doc.graph(), object), None);
}

#[test]
fn deleting_keeps_an_object_set_aside_that_something_else_refers_to() {
    let (mut doc, _, object) = rectangle();
    let shift = Vector::new(50.0, 0.0);
    let instance = ops::duplicate_linked(&mut doc, &[object], shift).expect("an instance")[0].copy;
    set_aside(&mut doc, object);
    let info = info_of(&mut doc, object, ObjectSpace::World);
    ops::delete(&mut doc, instance).expect("deleted");
    assert!(doc.graph().node(object).is_some());
    let input = SocketRef::new(info, koebi_doc::kinds::object_info::OBJECT.index());
    assert_eq!(doc.graph().reference(input), Some(object));
}

#[test]
fn deleting_takes_along_an_object_set_aside_that_only_what_goes_refers_to() {
    let (mut doc, stack, object) = rectangle();
    set_aside(&mut doc, object);
    let shown = ops::add_shape(&mut doc, stack, Shape::Path(Path::default())).expect("a path");
    let data = source(&doc, shown, path_object::GEOMETRY.index());
    refer(&mut doc, data, path_data::OBJECT.index(), Some(object)).expect("referred");
    let before = doc.graph().clone();
    ops::delete(&mut doc, shown).expect("deleted");
    assert!(doc.graph().node(object).is_none());
    assert!(doc.graph().node(data).is_none());
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(
        doc.graph()
            .reference(SocketRef::new(data, path_data::OBJECT.index())),
        Some(object)
    );
}

#[test]
fn make_single_keeps_what_refers_to_the_instance_and_follows_references_among_its_copies() {
    let (mut doc, stack, clipped) = rectangle();
    // A path object clipping the rectangle, its points the rectangle's.
    let host = ops::add_shape(&mut doc, stack, Shape::Path(Path::default())).expect("a path");
    ops::clip_inside(&mut doc, &[clipped], host).expect("clipped");
    let data = source(&doc, host, path_object::GEOMETRY.index());
    refer(&mut doc, data, path_data::OBJECT.index(), Some(clipped)).expect("referred");
    let shift = Vector::new(50.0, 0.0);
    let instance = ops::duplicate_linked(&mut doc, &[host], shift).expect("an instance")[0].copy;
    let info = info_of(&mut doc, instance, ObjectSpace::World);
    let referring = SocketRef::new(info, koebi_doc::kinds::object_info::OBJECT.index());
    let before = doc.graph().clone();
    ops::make_single(&mut doc, instance).expect("made single");
    let graph = doc.graph();
    assert_eq!(kind_of(&doc, instance), Some(path_object::KIND.id));
    assert_eq!(graph.reference(referring), Some(instance));
    // Its points, those of its own copy of what it clips.
    let own = source(&doc, instance, path_object::GEOMETRY.index());
    let referred = graph
        .reference(SocketRef::new(own, path_data::OBJECT.index()))
        .expect("a reference");
    assert_ne!(referred, clipped);
    assert_eq!(transforms::holder(graph, referred), Some(instance));
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.graph().reference(referring), Some(instance));
}
