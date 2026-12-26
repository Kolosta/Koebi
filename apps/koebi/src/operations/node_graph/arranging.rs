//! **Arrange** ([`super`]): lays the selected nodes out again, or every node of the graph when
//! none is selected, in one step (*Arrange Nodes*). Each loses the place someone gave it
//! ([`ops::place_nodes`] with `None`), so the editor's automatic layout puts it to the left of
//! what it feeds, as the nodes no one placed (ADR 0028, *Placement in the Node Graph*); the
//! others keep theirs.

use koebi_doc::ops;
use koebi_doc::session::Session;
use koebi_i18n::n_;
use koebi_input::ActionDef;

use super::{Operation, Outcome, at, graph, selected};
use crate::editors::node_graph::NODE_GRAPH;

/// Lays the selected nodes out again, or every node when none is selected.
pub(crate) static ARRANGE: ActionDef = ActionDef {
    id: "node-graph.arrange",
    label: n_!("Arrange"),
    description: n_!(
        "Lays the selected nodes out again, or every node when none is selected: each goes back \
        to the left of what it feeds, where the editor puts the nodes no one placed."
    ),
    context: NODE_GRAPH,
    defaults: &[],
    repeats: false,
    when: None,
    hint: None,
};

/// Lays the selected nodes out again, or every node when none is selected, in one step.
#[derive(Debug)]
pub(crate) struct Arrange;

impl Operation for Arrange {
    fn action(&self) -> &'static ActionDef {
        &ARRANGE
    }

    /// Allocates nothing: the menus poll it every frame they show.
    fn poll(&self, session: &Session) -> bool {
        let Some(graph) = graph(session).filter(|_| session.owner().is_none()) else {
            return false;
        };
        let is_placed = |node| graph.node(node).is_some_and(|node| node.position.is_some());
        if selected(session).next().is_some() {
            selected(session).any(is_placed)
        } else {
            graph.nodes().any(|node| node.position.is_some())
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let mut places: Vec<_> = selected(session).map(|node| (node, None)).collect();
        if places.is_empty() {
            places.extend(graph.nodes().map(|node| (node.id(), None)));
        }
        let at = at(session).to_vec();
        match session.run(n_!("Arrange Nodes"), |document| {
            ops::place_nodes(document, &at, &places)
        }) {
            Ok(0) => Outcome::Nothing,
            Ok(_) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!("the node graph's nodes could not be arranged: {error:?}");
                Outcome::Nothing
            }
        }
    }
}
