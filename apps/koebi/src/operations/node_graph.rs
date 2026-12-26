//! The Node Graph's operations: what its keys do to the nodes it selects.
//!
//! - **Delete** (X, Delete): the selected nodes, in one step ([`ops::remove_nodes`]): an object
//!   as the Viewport deletes it, with what only it uses; any other node alone, its links with
//!   it. The document's output, its pages and their stacks stay, which the document needs, and
//!   the Info editor says so. What went leaves the selection, with its points and its marks.

use koebi_core::input::Key;
use koebi_doc::ops::{self, OpError, Removal};
use koebi_doc::{Graph, NodeId, Selection, Session};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};

use super::{Operation, Outcome};
use crate::editors::node_graph::NODE_GRAPH;

/// Deletes the selected nodes.
pub(crate) static DELETE: ActionDef = ActionDef {
    id: "node-graph.delete",
    label: n_!("Delete"),
    description: n_!(
        "Deletes the selected nodes: an object with what only it uses, any other node alone with \
        its links. The document's output, its pages and their stacks stay."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::X), Shortcut::key(Key::Delete)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 7)),
};

/// Deletes the selected nodes, in one step.
#[derive(Debug)]
pub(crate) struct Delete;

impl Operation for Delete {
    fn action(&self) -> &'static ActionDef {
        &DELETE
    }

    fn poll(&self, session: &Session) -> bool {
        let document = session.document();
        session.owner().is_none()
            && (document.selection().nodes().iter())
                .any(|&node| document.graph().node(node).is_some())
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let document = session.document();
        let nodes: Vec<_> = (document.selection().nodes().iter().copied())
            .filter(|&node| document.graph().node(node).is_some())
            .collect();
        let removed = session.run(n_!("Delete"), |document| {
            let removal = ops::remove_nodes(document, &nodes)?;
            if let Some(selection) = without_gone(document.selection(), document.graph()) {
                document.select(selection, n_!("Select"));
            }
            Ok::<Removal, OpError>(removal)
        });
        let kept =
            tr("The document's output, its pages and their stacks stay: the document needs them.");
        match removed {
            Ok(Removal {
                removed: 0,
                kept: 0,
            }) => Outcome::Nothing,
            Ok(Removal { removed: 0, .. }) => Outcome::Refused(kept.to_owned()),
            Ok(Removal { kept: 0, .. }) => Outcome::Done(None),
            Ok(Removal { .. }) => Outcome::Done(Some(kept.to_owned())),
            Err(error) => {
                koebi_core::warn!("the node graph's selection could not be deleted: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// `selection` without what names a node `graph` no longer holds, when it names one: nodes,
/// objects, Edit mode's points of those objects and Line Mark mode's marks of those strokes,
/// which would feed the operations of those modes otherwise.
fn without_gone(selection: &Selection, graph: &Graph) -> Option<Selection> {
    let is_gone = |node: NodeId| graph.node(node).is_none();
    let mut kept = selection.clone();
    for &node in selection.nodes().iter().filter(|&&node| is_gone(node)) {
        kept.deselect_node(node);
    }
    for &object in selection
        .objects()
        .iter()
        .filter(|&&object| is_gone(object))
    {
        kept.deselect(object);
    }
    for &element in selection
        .elements()
        .iter()
        .filter(|element| is_gone(element.object))
    {
        kept.deselect_element(element);
    }
    for &mark in selection.marks().iter().filter(|mark| is_gone(mark.stroke)) {
        kept.deselect_mark(mark);
    }
    (kept != *selection).then_some(kept)
}

/// The Node Graph's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 1] = [&Delete];
