//! The nodes' places in the Node Graph: kept when set, none when not, and the origin of files
//! older than graph format 7 read as unplaced.

use super::super::*;
use super::{copy, each_of, file_of, keep, rich, with_graph};
use crate::NodeId;
use crate::graph::Graph;

/// `rich()` with every node, a node group's included, at the origin, but `moved` at (5, 5).
fn placed(moved: NodeId) -> (Document, Point) {
    let rich = rich();
    let (graph, collections, swatches, setup) = rich.content();
    let mut graph = graph.clone();
    let origin = |graph: &mut Graph| {
        let ids: Vec<_> = graph.nodes().map(crate::Node::id).collect();
        for id in ids {
            graph.node_mut(id).expect("a node").position = Some(Point::ORIGIN);
        }
    };
    origin(&mut graph);
    let groups: Vec<_> = graph.groups().map(|(id, _)| id).collect();
    assert_ne!(groups, []);
    for group in groups {
        origin(&mut graph.group_mut(group).expect("a group").graph);
    }
    let there = Point::new(5.0, 5.0);
    graph.node_mut(moved).expect("a node").position = Some(there);
    let doc = Document::restored(graph, collections.clone(), swatches.clone(), setup);
    (doc, there)
}

/// Every node's place, a node group's included, by graph.
fn places(doc: &Document) -> Vec<Vec<(NodeId, Option<Point>)>> {
    let of = |graph: &Graph| {
        graph
            .nodes()
            .map(|node| (node.id(), node.position))
            .collect()
    };
    let graph = doc.content().0;
    std::iter::once(of(graph))
        .chain(graph.groups().map(|(_, group)| of(&group.graph)))
        .collect()
}

#[test]
fn nodes_at_the_origin_are_placed_there_but_unplaced_before_format_7() {
    let moved = rich()
        .content()
        .0
        .nodes()
        .next()
        .map(crate::Node::id)
        .expect("a node");
    let (doc, there) = placed(moved);
    let bytes = write(&file_of(doc));
    // As written: each where it was put.
    let (now, issues) = read(&bytes).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let all = places(&now.document);
    assert!(all.iter().flatten().all(|&(_, at)| at.is_some()), "{all:?}");
    // Format 6: no one placed a node at the origin, a node group's neither; the one moved
    // away stays where it is.
    let old = with_graph(&bytes, |record| {
        copy(record, &|writer, field| {
            if field.name == "format" {
                writer.uint("format", 6);
            } else {
                keep(writer, field);
            }
        })
    });
    let (then, issues) = read(&old).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let mut graphs = places(&then.document).into_iter();
    let top = graphs.next().expect("the top level");
    for (id, at) in top {
        assert_eq!(at, (id == moved).then_some(there), "{id:?}");
    }
    let inner: Vec<_> = graphs.flatten().collect();
    assert_ne!(inner, []);
    assert!(inner.iter().all(|&(_, at)| at.is_none()), "{inner:?}");
}

#[test]
fn a_place_that_is_no_number_reads_as_unplaced() {
    let moved = rich()
        .content()
        .0
        .nodes()
        .next()
        .map(crate::Node::id)
        .expect("a node");
    let bytes = write(&file_of(placed(moved).0));
    let damaged = with_graph(&bytes, |record| {
        each_of(record, "nodes", &|_, node| {
            copy(node, &|writer, field| {
                if field.name == "position" {
                    writer.floats("position", &[f64::NAN, 1.0]);
                } else {
                    keep(writer, field);
                }
            })
        })
    });
    let (file, issues) = read(&damaged).expect("a document");
    assert_eq!(issues, [], "{issues:?}");
    let top = places(&file.document).swap_remove(0);
    assert_ne!(top, []);
    assert!(top.iter().all(|&(_, at)| at.is_none()), "{top:?}");
}
