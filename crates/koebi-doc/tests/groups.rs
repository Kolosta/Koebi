//! Node groups changed by edits (ADR 0036): adding, renaming, removing groups, and edits inside
//! their graphs. Each is a step whose undo gives the document back, what a group may not hold is
//! refused, and files keep what the edits made. Interfaces have tests of their own
//! (`group_interfaces.rs`).

mod tint;

use std::sync::Arc;

use koebi_doc::eval::Evaluator;
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{document, fill, float, page, path_object, swatch};
use koebi_doc::{Document, Edit, EditError, GroupId, Interface, KindRef, NodeId, SocketRef, Value};
use koebi_geom::{Point, Rect};
use tint::{RED, drawn, ends, painted, square, tint};

/// `edit`, inside group `id`.
fn in_group(id: GroupId, edit: Edit) -> Edit {
    Edit::InGroup {
        id,
        edit: Box::new(edit),
    }
}

#[test]
fn a_group_is_added_renamed_and_removed_in_steps_undone_and_redone() {
    let (mut doc, _, _) = square();
    let before = doc.graph().clone();
    let id = doc
        .add_group("Tint", Interface::default())
        .expect("a group");
    let added = doc.graph().clone();
    assert_eq!(doc.graph().group(id).expect("the group").name, "Tint");
    // Its graph holds its input and output.
    ends(&doc, id);
    doc.apply(Edit::RenameGroup {
        id,
        name: "Shade".into(),
    })
    .expect("renamed");
    assert_eq!(doc.graph().group(id).expect("the group").name, "Shade");
    // Used, it stays.
    let user = doc.use_group(id).expect("a use");
    assert_eq!(
        doc.apply(Edit::RemoveGroup(id)),
        Err(EditError::GroupInUse(id))
    );
    doc.apply(Edit::RemoveNode(user)).expect("removed");
    let unused = doc.graph().clone();
    doc.apply(Edit::RemoveGroup(id)).expect("removed");
    assert!(doc.graph().group(id).is_none());
    assert!(doc.undo());
    assert_eq!(*doc.graph(), unused);
    for _ in 0..3 {
        assert!(doc.undo());
    }
    assert_eq!(*doc.graph(), added);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    // Redone, the same group under the same id.
    assert!(doc.redo());
    assert_eq!(*doc.graph(), added);
}

#[test]
fn edits_inside_a_group_are_steps_and_reach_its_uses() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    // Unlinked inside, the fill takes its own opacity.
    let (input, _) = ends(&doc, group);
    let inside = &doc.graph().group(group).expect("the group").graph;
    let opacity = SocketRef::new(inner, fill::OPACITY.index());
    let link = inside.links_into(opacity)[0];
    assert_eq!(
        inside.link_of(link).expect("a link").from,
        SocketRef::new(input, 1)
    );
    let in_group = |edit: Edit| Edit::InGroup {
        id: group,
        edit: Box::new(edit),
    };
    doc.apply(in_group(Edit::Unlink(link))).expect("unlinked");
    doc.apply(in_group(Edit::SetInput {
        node: inner,
        index: fill::OPACITY.index(),
        value: Value::Float(0.25),
    }))
    .expect("set");
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.25)]);
    let edited = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 1.0)]);
    assert!(doc.undo());
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.redo());
    assert!(doc.redo());
    assert_eq!(*doc.graph(), edited);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.25)]);
}

#[test]
fn a_group_never_holds_what_holds_or_follows_the_document() {
    let (mut doc, _, _) = square();
    let (group, _) = tint(&mut doc);
    let before = doc.graph().clone();
    for kind in [path_object::KIND, page::KIND, document::KIND, swatch::KIND] {
        let added = doc.add_node_in(&[group], KindRef::Static(kind));
        assert!(matches!(added, Err(EditError::Misplaced(_))), "{}", kind.id);
    }
    // Its input and output stay, and none comes again, inside or out.
    let (input, output) = ends(&doc, group);
    for end in [input, output] {
        let removed = doc.apply(Edit::InGroup {
            id: group,
            edit: Box::new(Edit::RemoveNode(end)),
        });
        assert_eq!(removed, Err(EditError::GroupEnd(end)));
    }
    let interface = Arc::clone(&doc.graph().group(group).expect("the group").interface);
    let added = doc.add_node_in(&[group], KindRef::GroupInput(Arc::clone(&interface)));
    assert!(matches!(added, Err(EditError::Misplaced(_))));
    let mut top = doc.graph().clone();
    let stray = top.new_node(KindRef::GroupOutput(interface), "Group output");
    assert_eq!(
        doc.apply(Edit::AddNode(Box::new(stray.clone()))),
        Err(EditError::Misplaced(stray.id()))
    );
    // The document's own edits do not go inside.
    let setup = Edit::SetSetup(doc.setup());
    assert_eq!(
        doc.apply(Edit::InGroup {
            id: group,
            edit: Box::new(setup),
        }),
        Err(EditError::NotInGroup)
    );
    assert_eq!(*doc.graph(), before);
}

#[test]
fn a_group_never_uses_itself_directly_or_through_another() {
    let (mut doc, _, _) = square();
    let (outer, _) = tint(&mut doc);
    let (inner, _) = tint(&mut doc);
    let use_of = |doc: &Document, group: GroupId| KindRef::Group {
        group,
        interface: Arc::clone(&doc.graph().group(group).expect("a group").interface),
    };
    doc.add_node_in(&[outer], use_of(&doc, inner))
        .expect("a use inside another group");
    let before = doc.graph().clone();
    for (inside, used) in [(outer, outer), (inner, outer)] {
        let added = doc.add_node_in(&[inside], use_of(&doc, used));
        assert!(matches!(added, Err(EditError::Misplaced(_))), "{added:?}");
    }
    assert_eq!(*doc.graph(), before);
}

#[test]
fn files_keep_what_group_edits_made() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    doc.apply(Edit::RenameGroup {
        id: group,
        name: "Shade".into(),
    })
    .expect("renamed");
    let value = doc
        .add_node_in(&[group], KindRef::Static(float::KIND))
        .expect("a value");
    doc.link_in(
        &[group],
        SocketRef::new(value, 0),
        SocketRef::new(inner, fill::OPACITY.index()),
    )
    .expect("a link");
    let graph = doc.graph().clone();
    let mut evaluator = Evaluator::new();
    let expected = drawn(&mut evaluator, &doc);
    let bytes = file::write(&DocumentFile {
        document: doc,
        meta: Meta {
            application: "0.1.0".into(),
            created: 0,
            modified: 0,
            name: "Groups".into(),
            module: "koebi.design".into(),
        },
        zone: PreviewZone::Rect(Rect::new(Point::new(0.0, 0.0), Point::new(10.0, 10.0))),
        preview: None,
        kept: Vec::new(),
    });
    let (read, issues) = file::read(&bytes).expect("read back");
    assert_eq!(issues, []);
    assert_eq!(*read.document.graph(), graph);
    assert_eq!(drawn(&mut Evaluator::new(), &read.document), expected);
}

#[test]
fn a_group_used_only_inside_another_group_stays() {
    let (mut doc, _, _) = square();
    let (outer, _) = tint(&mut doc);
    let (inner, _) = tint(&mut doc);
    let interface = Arc::clone(&doc.graph().group(inner).expect("a group").interface);
    let user = doc
        .add_node_in(
            &[outer],
            KindRef::Group {
                group: inner,
                interface,
            },
        )
        .expect("a use");
    assert_eq!(
        doc.apply(Edit::RemoveGroup(inner)),
        Err(EditError::GroupInUse(inner))
    );
    doc.apply(in_group(outer, Edit::RemoveNode(user)))
        .expect("removed");
    doc.apply(Edit::RemoveGroup(inner)).expect("removed");
    assert!(doc.graph().group(inner).is_none());
}

#[test]
fn a_node_removed_inside_a_group_comes_back_with_its_links() {
    let (mut doc, object, paint) = square();
    let (group, inner) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    let before = doc.graph().clone();
    doc.apply(in_group(group, Edit::RemoveNode(inner)))
        .expect("removed");
    let inside = &doc.graph().group(group).expect("the group").graph;
    assert!(inside.node(inner).is_none());
    assert_eq!(inside.links().count(), 0);
    assert_eq!(drawn(&mut evaluator, &doc), []);
    let removed = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.redo());
    assert_eq!(*doc.graph(), removed);
    assert_eq!(drawn(&mut evaluator, &doc), []);
}

#[test]
fn a_link_replacing_another_inside_a_group_is_one_step_and_one_that_fails_changes_nothing() {
    let (mut doc, _, _) = square();
    let (group, inner) = tint(&mut doc);
    let value = doc
        .add_node_in(&[group], KindRef::Static(float::KIND))
        .expect("a value");
    let opacity = SocketRef::new(inner, fill::OPACITY.index());
    let (steps, before) = (doc.undo_labels().count(), doc.graph().clone());
    let link = doc
        .link_in(&[group], SocketRef::new(value, 0), opacity)
        .expect("a link");
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let inside = &doc.graph().group(group).expect("the group").graph;
    assert_eq!(inside.links_into(opacity), [link]);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    // A missing node, then a missing output: the link the input holds stays.
    let missing = NodeId(999);
    assert_eq!(
        doc.link_in(&[group], SocketRef::new(missing, 0), opacity),
        Err(EditError::NoNode(missing))
    );
    let failed = doc.link_in(&[group], SocketRef::new(value, 7), opacity);
    assert!(
        matches!(failed, Err(EditError::LinkDoesNotFit(_))),
        "{failed:?}"
    );
    assert_eq!(*doc.graph(), before);
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn a_use_of_a_missing_group_or_with_another_interface_is_refused() {
    let (mut doc, _, _) = square();
    let (group, _) = tint(&mut doc);
    let (other, _) = tint(&mut doc);
    let before = doc.graph().clone();
    let missing = GroupId(999);
    for used in [missing, group] {
        let kind = KindRef::Group {
            group: used,
            interface: Arc::new(Interface::default()),
        };
        assert_eq!(
            doc.add_node_in(&[other], kind.clone()),
            Err(EditError::Group(used))
        );
        let node = doc.graph().clone().new_node(kind, "Use");
        assert_eq!(
            doc.apply(Edit::AddNode(Box::new(node))),
            Err(EditError::Group(used))
        );
    }
    assert_eq!(*doc.graph(), before);
}
