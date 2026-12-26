//! The unused sockets a node shows in the Node Graph (ADR 0035): written only when shown, kept
//! through a file for every node, a node group's and an unknown kind's included.

use std::cell::Cell;

use super::super::*;
use super::{copy, each_of, file_of, keep, rich, with_graph};
use crate::NodeId;
use crate::graph::Graph;
use crate::kinds::fill;

/// Each node showing its unused sockets, a node group's included, by graph.
fn showing(doc: &Document) -> Vec<Vec<NodeId>> {
    let of = |graph: &Graph| {
        (graph.nodes())
            .filter(|node| node.is_showing_unused)
            .map(crate::Node::id)
            .collect()
    };
    let graph = doc.content().0;
    std::iter::once(of(graph))
        .chain(graph.groups().map(|(_, group)| of(&group.graph)))
        .collect()
}

#[test]
fn the_unused_sockets_a_node_shows_are_kept_and_written_only_when_shown() {
    let rich = rich();
    let (graph, collections, swatches, setup) = rich.content();
    let mut graph = graph.clone();
    let first = graph.nodes().next().map(crate::Node::id).expect("a node");
    graph.node_mut(first).expect("a node").is_showing_unused = true;
    let group = graph.groups().map(|(id, _)| id).next().expect("a group");
    let inner = &mut graph.group_mut(group).expect("a group").graph;
    let inside = inner.nodes().next().map(crate::Node::id).expect("a node");
    inner.node_mut(inside).expect("a node").is_showing_unused = true;
    let doc = Document::restored(graph, collections.clone(), swatches.clone(), setup);
    let bytes = write(&file_of(doc));
    let (file, issues) = read(&bytes).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let mut graphs = showing(&file.document).into_iter();
    assert_eq!(graphs.next(), Some(vec![first]));
    let inner: Vec<_> = graphs.flatten().collect();
    assert_eq!(inner, [inside]);
    // At the top level, one field, the shown node's: none for the others.
    let written = Cell::new(0);
    with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            copy(node, &|writer, field| {
                written.set(written.get() + usize::from(field.name == "unused-shown"));
                keep(writer, field);
            })
        })
    });
    assert_eq!(written.get(), 1, "the top level's");
}

#[test]
fn a_node_of_an_unknown_kind_keeps_the_unused_sockets_it_shows_and_hides_them_for_good() {
    let bytes = write(&file_of(rich()));
    // Every fill becomes a kind from the future, showing its unused sockets.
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
                writer.bool("unused-shown", true);
            }
            writer
        })
    });
    let (file, _) = read(&future).expect("a document");
    let (graph, collections, swatches, setup) = file.document.content();
    let opaque: Vec<_> = (graph.nodes())
        .filter(|node| node.kind().id() == "koebi.future.glow")
        .map(crate::Node::id)
        .collect();
    assert_ne!(opaque, []);
    assert_eq!(showing(&file.document)[0], opaque);
    // Hidden again: the field its data kept does not show them once more.
    let mut graph = graph.clone();
    for &id in &opaque {
        graph.node_mut(id).expect("a node").is_showing_unused = false;
    }
    let hidden = Document::restored(graph, collections.clone(), swatches.clone(), setup);
    let (back, _) = read(&write(&file_of(hidden))).expect("a document");
    assert_eq!(showing(&back.document)[0], []);
}
