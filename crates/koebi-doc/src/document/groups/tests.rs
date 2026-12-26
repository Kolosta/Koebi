//! Edits on node groups as a file may hold them but edits could not make them: nodes a group may
//! not hold, a use of a group inside itself, groups without their ends, groups defined inside
//! groups. Each edit applies, and its undo and redo give the document back; new groups and uses
//! that edits could not make are refused.

use std::sync::Arc;

use crate::collection::Collections;
use crate::graph::{Graph, GroupId, GroupSocket, Interface, KindRef, NodeGroup, SocketRef};
use crate::kinds::{float, path_object, swatch};
use crate::setup::Setup;
use crate::swatch::Swatches;
use crate::value::{Quantity, SocketType};
use crate::{Document, Edit, EditError};

/// A document holding `graph`, as a file gives it.
fn opened(graph: Graph) -> Document {
    Document::restored(
        graph,
        Collections::default(),
        Swatches::default(),
        Setup::default(),
    )
}

/// Applies `edit` as a step, then undoes and redoes it: each gives the graph back.
fn round_trip(doc: &mut Document, edit: Edit) {
    let before = doc.graph().clone();
    doc.apply(edit).expect("the edit applies");
    let after = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert!(doc.redo());
    assert_eq!(*doc.graph(), after);
}

/// A change of a new group, given its id and the id of a group the document has.
type Change = fn(&mut NodeGroup, GroupId, GroupId);

/// An interface of one number input.
fn one_number() -> Interface {
    Interface {
        inputs: vec![GroupSocket {
            name: "Number".into(),
            ty: SocketType::Float,
            quantity: Quantity::Scalar,
        }],
        outputs: Vec::new(),
    }
}

#[test]
fn nodes_a_file_put_in_a_group_that_edits_refuse_are_removed_and_put_back() {
    let mut graph = Graph::new();
    let id = graph.add_group("Group", Interface::default());
    let interface = Arc::clone(&graph.group(id).unwrap().interface);
    let inner = &mut graph.group_mut(id).unwrap().graph;
    let object = inner.add(KindRef::Static(path_object::KIND), "Object");
    let reference = inner.add(KindRef::Static(swatch::KIND), "Swatch");
    let itself = inner.add(
        KindRef::Group {
            group: id,
            interface,
        },
        "Itself",
    );
    let mut doc = opened(graph);
    for node in [object, reference, itself] {
        round_trip(
            &mut doc,
            Edit::InGroup {
                id,
                edit: Box::new(Edit::RemoveNode(node)),
            },
        );
    }
}

#[test]
fn groups_a_file_holds_that_edits_could_not_make_are_removed_and_put_back() {
    let mut graph = Graph::new();
    let holding = graph.add_group("Holding", Interface::default());
    (graph.group_mut(holding).unwrap().graph).add(KindRef::Static(path_object::KIND), "Object");
    let bare = graph.add_group("Bare", Interface::default());
    graph.group_mut(bare).unwrap().graph = Graph::new();
    let nesting = graph.add_group("Nesting", Interface::default());
    (graph.group_mut(nesting).unwrap().graph).add_group("Inner", Interface::default());
    let mut doc = opened(graph);
    for id in [holding, bare, nesting] {
        round_trip(&mut doc, Edit::RemoveGroup(id));
    }
}

#[test]
fn edits_reach_groups_a_file_defines_inside_groups() {
    let mut graph = Graph::new();
    let outer = graph.add_group("Outer", Interface::default());
    let inner = (graph.group_mut(outer).unwrap().graph).add_group("Inner", one_number());
    assert!(
        graph.group(inner).is_none(),
        "the inner id is the outer graph's"
    );
    let mut doc = opened(graph);
    let inner_graph = |doc: &mut Document| {
        (doc.graph_mut().group_graph_mut(outer).unwrap())
            .group_graph_mut(inner)
            .unwrap()
            .new_node(KindRef::Static(float::KIND), "Number")
    };
    let node = inner_graph(&mut doc);
    let added = node.id();
    round_trip(
        &mut doc,
        Edit::InGroup {
            id: outer,
            edit: Box::new(Edit::InGroup {
                id: inner,
                edit: Box::new(Edit::AddNode(Box::new(node))),
            }),
        },
    );
    let found = &doc.graph().group(outer).unwrap().graph;
    assert!(found.group(inner).unwrap().graph.node(added).is_some());
    // A use of the inner group: its id is found in the outer group's graph, not at the top.
    let kind = KindRef::Group {
        group: inner,
        interface: Arc::clone(&found.group(inner).unwrap().interface),
    };
    let user = (doc.graph_mut().group_graph_mut(outer).unwrap()).new_node(kind.clone(), "Inner");
    round_trip(
        &mut doc,
        Edit::InGroup {
            id: outer,
            edit: Box::new(Edit::AddNode(Box::new(user))),
        },
    );
    let at_top = doc.graph_mut().new_node(kind, "Inner");
    assert_eq!(
        doc.apply(Edit::AddNode(Box::new(at_top))),
        Err(EditError::Group(inner))
    );
}

#[test]
fn new_groups_that_edits_could_not_make_are_refused() {
    let mut doc = Document::new();
    let used = doc.add_group("Used", one_number()).unwrap();
    let changes: [(&str, Change); 8] = [
        ("an object", |group, _, _| {
            group
                .graph
                .add(KindRef::Static(path_object::KIND), "Object");
        }),
        ("no Group Output", |group, _, _| {
            let output = (group.graph.nodes())
                .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
                .map(crate::Node::id)
                .unwrap();
            group.graph.remove(output);
        }),
        ("a second Group Input", |group, _, _| {
            let interface = Arc::clone(&group.interface);
            group.graph.add(KindRef::GroupInput(interface), "Input");
        }),
        ("ends of another interface", |group, _, _| {
            group.interface = Arc::new(one_number());
        }),
        ("a group of its own", |group, _, _| {
            group.graph.add_group("Inner", Interface::default());
        }),
        ("a use of a missing group", |group, _, _| {
            let interface = Arc::new(Interface::default());
            let kind = KindRef::Group {
                group: GroupId(999),
                interface,
            };
            group.graph.add(kind, "Missing");
        }),
        ("a use with another interface", |group, _, used| {
            let interface = Arc::new(Interface::default());
            let kind = KindRef::Group {
                group: used,
                interface,
            };
            group.graph.add(kind, "Used");
        }),
        ("a use of itself", |group, id, _| {
            let interface = Arc::clone(&group.interface);
            group.graph.add(
                KindRef::Group {
                    group: id,
                    interface,
                },
                "Itself",
            );
        }),
    ];
    for (what, change) in changes {
        let (id, mut group) = doc.graph_mut().new_group("New", Interface::default());
        change(&mut group, id, used);
        let before = doc.graph().clone();
        let added = doc.apply(Edit::AddGroup {
            id,
            group: Box::new(group),
        });
        assert_eq!(added, Err(EditError::Group(id)), "{what}");
        assert_eq!(*doc.graph(), before, "{what}");
    }
    // A taken id; then a group as edits make it, which uses another.
    let (_, group) = doc.graph_mut().new_group("New", Interface::default());
    let taken = Edit::AddGroup {
        id: used,
        group: Box::new(group.clone()),
    };
    assert_eq!(doc.apply(taken), Err(EditError::Group(used)));
    let (id, mut group) = doc.graph_mut().new_group("New", Interface::default());
    let interface = Arc::clone(&doc.graph().group(used).unwrap().interface);
    group.graph.add(
        KindRef::Group {
            group: used,
            interface,
        },
        "Used",
    );
    round_trip(
        &mut doc,
        Edit::AddGroup {
            id,
            group: Box::new(group),
        },
    );
}

#[test]
fn nodes_and_links_are_added_at_an_address_the_top_graph_s_empty() {
    let mut doc = Document::new();
    // The empty address is the top graph's, as `add_node` and `link` add there.
    let a = doc.add_node_in(&[], KindRef::Static(float::KIND)).unwrap();
    let b = doc.add_node_in(&[], KindRef::Static(float::KIND)).unwrap();
    let value = float::VALUE.index();
    let link = doc
        .link_in(&[], SocketRef::new(a, value), SocketRef::new(b, value))
        .unwrap();
    assert_eq!(doc.graph().node(a).map(|node| &*node.name), Some("Float"));
    assert_eq!(
        doc.graph()
            .link_of(link)
            .map(|link| (link.from.node, link.to.node)),
        Some((a, b))
    );
    // Deeper, through a group a file defines inside a group: there, and not elsewhere.
    let mut graph = doc.graph().clone();
    let outer = graph.add_group("Outer", Interface::default());
    let inner = (graph.group_mut(outer).unwrap().graph).add_group("Inner", one_number());
    let mut doc = opened(graph);
    let path = [outer, inner];
    let c = doc
        .add_node_in(&path, KindRef::Static(float::KIND))
        .unwrap();
    let d = doc
        .add_node_in(&path, KindRef::Static(float::KIND))
        .unwrap();
    let inside = doc
        .link_in(&path, SocketRef::new(c, value), SocketRef::new(d, value))
        .unwrap();
    let graph = doc.graph_at(&path).unwrap();
    assert!(graph.node(c).is_some() && graph.link_of(inside).is_some());
    assert!(doc.graph_at(&[outer]).unwrap().node(c).is_none());
    // A group missing deep in the address changes nothing.
    let before = doc.graph().clone();
    let missing = GroupId(u64::MAX);
    assert_eq!(
        doc.add_node_in(&[outer, missing], KindRef::Static(float::KIND)),
        Err(EditError::Group(missing))
    );
    assert_eq!(
        doc.link_in(
            &[outer, missing],
            SocketRef::new(c, value),
            SocketRef::new(d, value)
        ),
        Err(EditError::Group(missing))
    );
    assert_eq!(*doc.graph(), before);
}
