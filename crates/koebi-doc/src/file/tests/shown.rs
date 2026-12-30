//! What a node shows in the Node Graph: its unused sockets unless it hides them (ADR 0040) and
//! a live preview (ADR 0037). Each flag written only when set, kept through a file for every
//! node, a node group's and an unknown kind's included; a node of an older format hides its
//! unused sockets unless it showed them.

use std::cell::Cell;

use super::super::*;
use super::{copy, each_of, file_of, keep, rich, with_graph};
use crate::graph::Graph;
use crate::kinds::fill;
use crate::{Node, NodeId};

/// A flag of a node saying what the Node Graph shows of it, and the field that writes it.
struct Flag {
    field: &'static str,
    get: fn(&Node) -> bool,
    set: fn(&mut Node, bool),
}

/// Each flag saying what the Node Graph shows of a node.
const FLAGS: [Flag; 2] = [
    Flag {
        field: "unused-hidden",
        get: |node| node.is_hiding_unused,
        set: |node, is_hidden| node.is_hiding_unused = is_hidden,
    },
    Flag {
        field: "preview-shown",
        get: |node| node.is_showing_preview,
        set: |node, is_shown| node.is_showing_preview = is_shown,
    },
];

/// `document` with every node hiding its unused sockets, a node group's included: what a file
/// of a format before 10 holding no `unused-shown` reads as.
pub(super) fn hiding_unused(document: &Document) -> Document {
    let (graph, collections, swatches, setup) = document.content();
    let mut graph = graph.clone();
    let hide = |graph: &mut Graph| {
        let nodes: Vec<NodeId> = graph.nodes().map(Node::id).collect();
        for node in nodes {
            graph.node_mut(node).expect("a node").is_hiding_unused = true;
        }
    };
    hide(&mut graph);
    let groups: Vec<_> = graph.groups().map(|(id, _)| id).collect();
    for group in groups {
        hide(&mut graph.group_mut(group).expect("a group").graph);
    }
    Document::restored(graph, collections.clone(), swatches.clone(), setup)
}

/// The file `bytes` with its graph's format said to be `format`.
pub(super) fn of_format(bytes: &[u8], format: u64) -> Vec<u8> {
    with_graph(bytes, |record| {
        copy(record, &|writer, field| {
            if field.name == "format" {
                writer.uint("format", format);
            } else {
                keep(writer, field);
            }
        })
    })
}

/// How many nodes of the top graph of the file `bytes` hold the field `name`.
fn written(bytes: &[u8], name: &str) -> usize {
    let written = Cell::new(0);
    with_graph(bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            copy(node, &|writer, field| {
                written.set(written.get() + usize::from(field.name == name));
                keep(writer, field);
            })
        })
    });
    written.get()
}

/// Each node whose `flag` is set, a node group's included, by graph.
fn flagged(doc: &Document, flag: &Flag) -> Vec<Vec<NodeId>> {
    let of = |graph: &Graph| {
        (graph.nodes())
            .filter(|node| (flag.get)(node))
            .map(Node::id)
            .collect()
    };
    let graph = doc.content().0;
    std::iter::once(of(graph))
        .chain(graph.groups().map(|(_, group)| of(&group.graph)))
        .collect()
}

#[test]
fn what_a_node_shows_is_kept_and_written_only_when_set() {
    for flag in &FLAGS {
        let rich = rich();
        let (graph, collections, swatches, setup) = rich.content();
        let mut graph = graph.clone();
        let first = graph.nodes().next().map(Node::id).expect("a node");
        (flag.set)(graph.node_mut(first).expect("a node"), true);
        let group = graph.groups().map(|(id, _)| id).next().expect("a group");
        let inner = &mut graph.group_mut(group).expect("a group").graph;
        let inside = inner.nodes().next().map(Node::id).expect("a node");
        (flag.set)(inner.node_mut(inside).expect("a node"), true);
        let doc = Document::restored(graph, collections.clone(), swatches.clone(), setup);
        let bytes = write(&file_of(doc));
        let (file, issues) = read(&bytes).expect("a document");
        assert_eq!(issues, [], "{}: {issues:?}", flag.field);
        let mut graphs = flagged(&file.document, flag).into_iter();
        assert_eq!(graphs.next(), Some(vec![first]), "{}", flag.field);
        let inner: Vec<_> = graphs.flatten().collect();
        assert_eq!(inner, [inside], "{}", flag.field);
        // The other flag stays down.
        let other = FLAGS
            .iter()
            .find(|other| other.field != flag.field)
            .expect("two");
        assert!(flagged(&file.document, other).iter().all(Vec::is_empty));
        // At the top level, one field, the flagged node's: none for the others.
        assert_eq!(
            written(&bytes, flag.field),
            1,
            "{}: the top level's",
            flag.field
        );
    }
}

#[test]
fn a_node_of_an_unknown_kind_keeps_its_flags_and_clears_them_for_good() {
    for flag in &FLAGS {
        let bytes = write(&file_of(rich()));
        // Every fill becomes a kind from the future, the flag set.
        let future = with_graph(&bytes, |record| {
            each_of(record, "nodes", &|_, node| {
                let fill = node.text("kind").unwrap() == Some(fill::KIND.id);
                let mut writer = copy(node, &|writer, field| {
                    if fill && field.name == "kind" {
                        writer.text("kind", "koebi.future.glow");
                    } else {
                        keep(writer, field);
                    }
                });
                if fill {
                    writer.bool(flag.field, true);
                }
                writer
            })
        });
        let (file, _) = read(&future).expect("a document");
        let (graph, collections, swatches, setup) = file.document.content();
        let opaque: Vec<_> = (graph.nodes())
            .filter(|node| node.kind().id() == "koebi.future.glow")
            .map(Node::id)
            .collect();
        assert_ne!(opaque, []);
        assert_eq!(flagged(&file.document, flag)[0], opaque, "{}", flag.field);
        // Cleared: the field its data kept does not set it once more.
        let mut graph = graph.clone();
        for &id in &opaque {
            (flag.set)(graph.node_mut(id).expect("a node"), false);
        }
        let hidden = Document::restored(graph, collections.clone(), swatches.clone(), setup);
        let (back, _) = read(&write(&file_of(hidden))).expect("a document");
        assert_eq!(flagged(&back.document, flag)[0], [], "{}", flag.field);
    }
}

#[test]
fn a_node_of_an_older_format_hides_its_unused_sockets_unless_it_showed_them() {
    let rich = rich();
    let first = (rich.content().0.nodes())
        .next()
        .map(Node::id)
        .expect("a node");
    let bytes = write(&file_of(rich));
    // Format 9: the first node shows them, as its `unused-shown` says; no other does.
    let shown = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            let mut writer = copy(node, &keep);
            if node.uint("id").unwrap() == Some(first.0) {
                writer.bool("unused-shown", true);
            }
            writer
        })
    });
    let (file, issues) = read(&of_format(&shown, 9)).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let graph = file.document.content().0;
    let every = |graph: &Graph| graph.nodes().map(Node::id).collect::<Vec<_>>();
    let mut hiding = flagged(&file.document, &FLAGS[0]).into_iter();
    let others: Vec<_> = (every(graph).into_iter())
        .filter(|&id| id != first)
        .collect();
    assert_eq!(hiding.next(), Some(others));
    // A node group's nodes, none showing them, hide them all.
    let inner: Vec<_> = (graph.groups())
        .flat_map(|(_, group)| every(&group.graph))
        .collect();
    assert_ne!(inner, []);
    assert_eq!(hiding.flatten().collect::<Vec<_>>(), inner);
}

#[test]
fn a_node_of_an_unknown_kind_and_an_older_format_hides_its_unused_sockets_unless_it_showed_them() {
    let rich = rich();
    let fills: Vec<NodeId> = (rich.content().0.nodes())
        .filter(|node| node.kind().id() == fill::KIND.id)
        .map(Node::id)
        .collect();
    assert!(fills.len() >= 2, "{fills:?}");
    let shown = fills[0];
    // Format 9: every fill a kind from the future, the first showing its unused sockets.
    let future = with_graph(&write(&file_of(rich)), |record| {
        each_of(record, "nodes", &|_, node| {
            let fill = node.text("kind").unwrap() == Some(fill::KIND.id);
            let mut writer = copy(node, &|writer, field| {
                if fill && field.name == "kind" {
                    writer.text("kind", "koebi.future.glow");
                } else {
                    keep(writer, field);
                }
            });
            if node.uint("id").unwrap() == Some(shown.0) {
                writer.bool("unused-shown", true);
            }
            writer
        })
    });
    let (file, _) = read(&of_format(&future, 9)).expect("a document");
    let graph = file.document.content().0;
    let is_hiding = |node: NodeId| graph.node(node).expect("a node").is_hiding_unused;
    assert!(
        fills
            .iter()
            .all(|&node| { graph.node(node).expect("a node").kind().id() == "koebi.future.glow" })
    );
    assert!(!is_hiding(shown));
    assert!(fills[1..].iter().all(|&node| is_hiding(node)));
    // Written again: `unused-hidden` for every node but the one showing them, and
    // `unused-shown` nowhere, not even in the data an unknown kind keeps.
    let again = write(&file);
    assert_eq!(written(&again, "unused-shown"), 0);
    assert_eq!(written(&again, "unused-hidden"), graph.nodes().count() - 1);
}
