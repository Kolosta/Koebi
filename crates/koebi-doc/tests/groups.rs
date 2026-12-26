//! Node groups changed by edits (ADR 0036): adding, renaming, removing groups and setting their
//! interface, and edits inside their graphs. Each is a step whose undo gives the document back,
//! what a group may not hold is refused, and files keep what the edits made.

use std::sync::Arc;

use koebi_core::LinearRgba;
use koebi_doc::eval::{Draw, Evaluator, Step};
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{color, document, fill, float, page, path_object, swatch};
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    Document, Edit, EditError, GroupId, GroupSocket, Interface, InterfaceChange, KindRef, NodeId,
    Quantity, SocketRef, SocketType, Value,
};
use koebi_geom::{Point, Rect, Vector};

const RED: LinearRgba = LinearRgba::new(1.0, 0.0, 0.0, 1.0);

fn socket(name: &str, ty: SocketType) -> GroupSocket {
    GroupSocket {
        name: name.into(),
        ty,
        quantity: Quantity::Scalar,
    }
}

/// A page with a 10 by 10 square: the document, the square and its fill.
fn square() -> (Document, NodeId, NodeId) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let object = ops::add_shape(
        &mut doc,
        page.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .expect("a square");
    let link = doc
        .graph()
        .links_into(SocketRef::new(object, path_object::PAINTS.index()))[0];
    let fill = doc.graph().link_of(link).expect("a link").from.node;
    doc.reset_history();
    (doc, object, fill)
}

/// The Group Input and Group Output nodes of group `id`.
fn ends(doc: &Document, id: GroupId) -> (NodeId, NodeId) {
    let graph = &doc.graph().group(id).expect("the group").graph;
    let find = |is_input: bool| {
        graph
            .nodes()
            .find(|node| match node.kind() {
                KindRef::GroupInput(_) => is_input,
                KindRef::GroupOutput(_) => !is_input,
                _ => false,
            })
            .map(koebi_doc::Node::id)
            .expect("an end")
    };
    (find(true), find(false))
}

/// A group painting a fill of the color entering it, and of the opacity entering it: its id and
/// the fill inside.
fn tint(doc: &mut Document) -> (GroupId, NodeId) {
    let interface = Interface {
        inputs: vec![
            socket("Color", SocketType::Color),
            socket("Opacity", SocketType::Float),
        ],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    let id = doc.add_group("Tint", interface).expect("a group");
    let (input, output) = ends(doc, id);
    let inner = doc
        .add_node_in(id, KindRef::Static(fill::KIND))
        .expect("a fill");
    let links = [
        (
            SocketRef::new(input, 0),
            SocketRef::new(inner, fill::COLOR.index()),
        ),
        (
            SocketRef::new(input, 1),
            SocketRef::new(inner, fill::OPACITY.index()),
        ),
        (
            SocketRef::new(inner, fill::PAINT.index()),
            SocketRef::new(output, 0),
        ),
    ];
    for (from, to) in links {
        doc.link_in(id, from, to).expect("a link");
    }
    (id, inner)
}

/// The square's fill replaced by a use of `group`, fed by a Color node of `color`, its opacity
/// set to `opacity`: the use and the Color node.
fn painted(
    doc: &mut Document,
    (object, paint): (NodeId, NodeId),
    group: GroupId,
) -> (NodeId, NodeId) {
    let source = doc.add_node(color::KIND).expect("a color");
    doc.apply(Edit::SetInput {
        node: source,
        index: color::COLOR.index(),
        value: Value::Color(RED),
    })
    .expect("set");
    let user = doc.use_group(group).expect("a use");
    doc.link(SocketRef::new(source, 0), SocketRef::new(user, 0))
        .expect("a link");
    doc.apply(Edit::SetInput {
        node: user,
        index: 1,
        value: Value::Float(0.5),
    })
    .expect("set");
    doc.apply(Edit::RemoveNode(paint)).expect("removed");
    doc.link(
        SocketRef::new(user, 0),
        SocketRef::new(object, path_object::PAINTS.index()),
    )
    .expect("a link");
    (user, source)
}

/// What the first page draws, from `evaluator` kept across edits, as a fresh one draws it.
fn drawn(evaluator: &mut Evaluator, doc: &Document) -> Vec<(LinearRgba, f64)> {
    let draws = |programs: &[Arc<koebi_doc::eval::Program>]| -> Vec<(LinearRgba, f64)> {
        programs
            .iter()
            .flat_map(|program| program.steps())
            .filter_map(|step| match step {
                Step::Draw(Draw { color, opacity, .. }) => Some((*color, *opacity)),
                _ => None,
            })
            .collect()
    };
    let kept = draws(evaluator.programs(doc));
    assert_eq!(kept, draws(Evaluator::new().programs(doc)));
    kept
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
        let added = doc.add_node_in(group, KindRef::Static(kind));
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
    let added = doc.add_node_in(group, KindRef::GroupInput(Arc::clone(&interface)));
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
    doc.add_node_in(outer, use_of(&doc, inner))
        .expect("a use inside another group");
    let before = doc.graph().clone();
    for (inside, used) in [(outer, outer), (inner, outer)] {
        let added = doc.add_node_in(inside, use_of(&doc, used));
        assert!(matches!(added, Err(EditError::Misplaced(_))), "{added:?}");
    }
    assert_eq!(*doc.graph(), before);
}

#[test]
fn an_interface_set_renumbers_the_links_and_values_on_it() {
    let (mut doc, object, paint) = square();
    let (group, _) = tint(&mut doc);
    let (user, _) = painted(&mut doc, (object, paint), group);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    let before = doc.graph().clone();
    // Opacity first, then Color, then a new input; the output stays.
    let swapped = Interface {
        inputs: vec![
            socket("Opacity", SocketType::Float),
            socket("Color", SocketType::Color),
            socket("Scale", SocketType::Float),
        ],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
        group,
        interface: swapped,
        inputs: vec![Some(1), Some(0)],
        outputs: vec![Some(0)],
    })))
    .expect("set");
    let graph = doc.graph();
    let node = graph.node(user).expect("the use");
    assert_eq!(node.kind().input_count(), 3);
    assert_eq!(node.input(0), Some(&Value::Float(0.5)));
    assert_eq!(graph.links_into(SocketRef::new(user, 1)).len(), 1);
    assert_eq!(graph.links_into(SocketRef::new(user, 0)), []);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
}

#[test]
fn an_interface_that_does_not_fit_changes_nothing() {
    let (mut doc, object, paint) = square();
    let (group, _) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let before = doc.graph().clone();
    let old = doc
        .graph()
        .group(group)
        .expect("the group")
        .interface
        .as_ref()
        .clone();
    let change = |interface: Interface, inputs: Vec<Option<usize>>| {
        Edit::SetInterface(Box::new(InterfaceChange {
            group,
            interface,
            inputs,
            outputs: vec![Some(0)],
        }))
    };
    let refused = [
        // The color, linked inside and on the use, goes.
        change(
            Interface {
                inputs: vec![socket("Opacity", SocketType::Float)],
                ..old.clone()
            },
            vec![None, Some(0)],
        ),
        // The opacity, linked inside, becomes a color.
        change(
            Interface {
                inputs: vec![
                    socket("Color", SocketType::Color),
                    socket("Opacity", SocketType::Color),
                ],
                ..old.clone()
            },
            vec![Some(0), Some(1)],
        ),
        // Two to one place.
        change(old.clone(), vec![Some(0), Some(0)]),
        // A mapping of another length.
        change(old.clone(), vec![Some(0)]),
    ];
    for edit in refused {
        assert_eq!(doc.apply(edit), Err(EditError::Interface(group)));
    }
    assert_eq!(*doc.graph(), before);
}

#[test]
fn a_socket_that_goes_must_hold_no_value_of_its_own() {
    let (mut doc, _, _) = square();
    let interface = Interface {
        inputs: vec![socket("Amount", SocketType::Float)],
        outputs: Vec::new(),
    };
    let group = doc.add_group("Amount", interface).expect("a group");
    let user = doc.use_group(group).expect("a use");
    let gone = |doc: &mut Document| {
        doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
            group,
            interface: Interface::default(),
            inputs: vec![None],
            outputs: Vec::new(),
        })))
    };
    doc.apply(Edit::SetInput {
        node: user,
        index: 0,
        value: Value::Float(0.7),
    })
    .expect("set");
    // Its value would be lost to undo: set back to zero first, it goes.
    assert_eq!(gone(&mut doc), Err(EditError::Interface(group)));
    doc.apply(Edit::SetInput {
        node: user,
        index: 0,
        value: Value::Float(0.0),
    })
    .expect("set");
    let before = doc.graph().clone();
    gone(&mut doc).expect("gone");
    assert_eq!(
        doc.graph()
            .node(user)
            .expect("the use")
            .kind()
            .input_count(),
        0
    );
    assert!(doc.undo());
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
        .add_node_in(group, KindRef::Static(float::KIND))
        .expect("a value");
    doc.link_in(
        group,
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
