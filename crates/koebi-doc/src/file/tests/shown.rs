//! What a node shows in the Node Graph: its unused sockets (ADR 0035) and a live preview (ADR
//! 0037). Each written only when shown, kept through a file for every node, a node group's and
//! an unknown kind's included.

use std::cell::Cell;

use super::super::*;
use super::{copy, each_of, file_of, keep, rich, with_graph};
use crate::graph::Graph;
use crate::kinds::fill;
use crate::{Node, NodeId};

/// A flag of a node shown in the Node Graph, and the field that writes it.
struct Flag {
    field: &'static str,
    get: fn(&Node) -> bool,
    set: fn(&mut Node, bool),
}

/// Each flag a node shows in the Node Graph.
const FLAGS: [Flag; 2] = [
    Flag {
        field: "unused-shown",
        get: |node| node.is_showing_unused,
        set: |node, is_shown| node.is_showing_unused = is_shown,
    },
    Flag {
        field: "preview-shown",
        get: |node| node.is_showing_preview,
        set: |node, is_shown| node.is_showing_preview = is_shown,
    },
];

/// Each node showing `flag`, a node group's included, by graph.
fn showing(doc: &Document, flag: &Flag) -> Vec<Vec<NodeId>> {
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
fn what_a_node_shows_is_kept_and_written_only_when_shown() {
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
        let mut graphs = showing(&file.document, flag).into_iter();
        assert_eq!(graphs.next(), Some(vec![first]), "{}", flag.field);
        let inner: Vec<_> = graphs.flatten().collect();
        assert_eq!(inner, [inside], "{}", flag.field);
        // The other flag stays down.
        let other = FLAGS
            .iter()
            .find(|other| other.field != flag.field)
            .expect("two");
        assert!(showing(&file.document, other).iter().all(Vec::is_empty));
        // At the top level, one field, the shown node's: none for the others.
        let written = Cell::new(0);
        with_graph(&bytes, |record| {
            each_of(record, "nodes", &|_, node| {
                copy(node, &|writer, field| {
                    written.set(written.get() + usize::from(field.name == flag.field));
                    keep(writer, field);
                })
            })
        });
        assert_eq!(written.get(), 1, "{}: the top level's", flag.field);
    }
}

#[test]
fn a_node_of_an_unknown_kind_keeps_what_it_shows_and_hides_it_for_good() {
    for flag in &FLAGS {
        let bytes = write(&file_of(rich()));
        // Every fill becomes a kind from the future, showing the flag.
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
        assert_eq!(showing(&file.document, flag)[0], opaque, "{}", flag.field);
        // Hidden again: the field its data kept does not show it once more.
        let mut graph = graph.clone();
        for &id in &opaque {
            (flag.set)(graph.node_mut(id).expect("a node"), false);
        }
        let hidden = Document::restored(graph, collections.clone(), swatches.clone(), setup);
        let (back, _) = read(&write(&file_of(hidden))).expect("a document");
        assert_eq!(showing(&back.document, flag)[0], [], "{}", flag.field);
    }
}
