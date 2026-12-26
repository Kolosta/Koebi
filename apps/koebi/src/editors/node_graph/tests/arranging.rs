//! *Arrange* (#421), from the context menu: the selected nodes laid out again in one step, the
//! others keeping their places; every node when none is selected; dimmed while no node it
//! would lay out has a place; undone in one step.

use koebi_core::Vec2;
use koebi_doc::{NodeId, Selection, kinds, ops};
use koebi_geom::Point;

use super::{Harness, document};
use crate::operations::node_graph::ARRANGE;
use crate::operations::{self, APPLICATION, Outcome};

/// The Node menu's *Arrange*.
const NODE_ARRANGE: usize = 14;
/// The Node Graph menu's *Arrange*.
const GRAPH_ARRANGE: usize = 5;

impl Harness {
    /// Selects `nodes` alone, as another editor would.
    fn select_nodes(&mut self, nodes: &[NodeId]) {
        let mut selection = Selection::default();
        for &node in nodes {
            selection.select_node(node);
        }
        self.session
            .select(APPLICATION, selection)
            .expect("selected");
        self.frame();
    }

    /// A corner of the graph where no node lies, on screen.
    #[track_caller]
    fn free_corner(&self) -> Vec2 {
        let rect = self.graph_rect().inset(6.0);
        let corners = [
            rect.min,
            Vec2::new(rect.max.x, rect.min.y),
            Vec2::new(rect.min.x, rect.max.y),
            rect.max,
        ];
        (corners.into_iter())
            .find(|&at| self.node_under(at).is_none())
            .expect("a corner free of nodes")
    }

    /// Whether *Arrange* would run.
    fn can_arrange(&self) -> bool {
        let arrange = operations::find(ARRANGE.id).expect("an operation");
        arrange.poll(&self.session)
    }
}

/// The document's node, which nothing reads: the rightmost one, apart from what the number's
/// layout follows.
fn output(harness: &Harness) -> NodeId {
    let graph = harness.shown_graph();
    let document = graph
        .nodes()
        .find(|node| node.kind().id() == kinds::document::KIND.id);
    document.expect("the document's node").id()
}

#[test]
fn arrange_lays_the_selected_nodes_out_again_in_one_step_the_others_keeping_their_places() {
    let (document, _, number, _) = document();
    let mut harness = Harness::wiring(document);
    let output = output(&harness);
    let kept = Point::new(2000.0, -300.0);
    harness.edit(|document| {
        ops::place_nodes(document, &[], &[(output, Some(kept))]).expect("placed");
    });
    harness.frame();
    let laid = harness.laid(number);
    // Moved far away, then arranged: back where the layout puts it.
    harness.edit(|document| {
        let far = Some(Point::new(-900.0, 400.0));
        ops::place_nodes(document, &[], &[(number, far)]).expect("placed");
    });
    harness.select_nodes(&[number]);
    assert_ne!(harness.laid(number), laid);
    assert!(harness.can_arrange());
    let steps = harness.steps().len();
    harness.right_click(harness.free_corner());
    assert_eq!(harness.choose(NODE_ARRANGE), [Outcome::Done(None)]);
    assert_eq!(harness.placed(number), None);
    assert_eq!(harness.laid(number), laid);
    assert_eq!(harness.placed(output), Some(kept));
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Arrange Nodes"));
    // Laid out already: nothing more to arrange among the selected nodes.
    assert!(!harness.can_arrange());
    // Undone in one step: where it was put.
    harness.edit(|document| assert!(document.undo()));
    harness.frame();
    assert_eq!(harness.placed(number), Some(Point::new(-900.0, 400.0)));
}

#[test]
fn with_no_node_selected_arrange_lays_every_node_out_again_then_is_dimmed() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    let graph = harness.shown_graph();
    let nodes: Vec<NodeId> = graph.nodes().map(koebi_doc::Node::id).collect();
    let laid: Vec<Point> = nodes.iter().map(|&node| harness.laid(node)).collect();
    // Nothing placed: nothing to arrange.
    assert!(!harness.can_arrange());
    harness.edit(|document| {
        let places = [
            (number, Some(Point::new(-900.0, 400.0))),
            (rectangle, Some(Point::new(-1200.0, -600.0))),
        ];
        ops::place_nodes(document, &[], &places).expect("placed");
    });
    harness.frame();
    assert!(harness.can_arrange());
    let steps = harness.steps().len();
    harness.right_click(harness.free_corner());
    assert_eq!(harness.choose(GRAPH_ARRANGE), [Outcome::Done(None)]);
    let graph = harness.shown_graph();
    assert!(graph.nodes().all(|node| node.position.is_none()));
    let again: Vec<Point> = nodes.iter().map(|&node| harness.laid(node)).collect();
    assert_eq!(again, laid);
    assert_eq!(harness.steps().len(), steps + 1);
    // Dimmed now, as every node is laid out.
    assert!(!harness.can_arrange());
}
