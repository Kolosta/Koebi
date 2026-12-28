//! What the selected nodes of the Node Graph show, each kept in the document for each node
//! ([`super`]):
//!
//! - **Toggle Hidden Sockets** (Ctrl+H): their unused sockets, in one step
//!   ([`ops::hide_unused`], ADR 0040): hidden unless every one already hides them, then shown;
//!   apart from the bar's switch hiding every node's.
//! - **Toggle Node Previews** (Shift+H): their live previews, in one step
//!   ([`ops::show_previews`], ADR 0037): what the first output of a picture of each gives (a
//!   layer, a geometry, a paint, a coverage), shown unless every one of them that can show one
//!   already does, then hidden. The others stay as they are.

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops;
use koebi_doc::session::Session;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};

use super::{Operation, Outcome, at, graph, is_editing, selected};
use crate::editors::node_graph::NODE_GRAPH;

/// Hides the unused sockets of the selected nodes, or shows them.
pub(crate) static HIDE_UNUSED: ActionDef = ActionDef {
    id: "node-graph.toggle-hidden-sockets",
    label: n_!("Toggle Hidden Sockets"),
    description: n_!(
        "Hides the unused sockets of the selected nodes, those no link uses and no field shows, \
        or shows them again when every one hides them. The document keeps it for each node."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::H).with(ModifierKey::Ctrl)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Hides the unused sockets of the selected nodes, or shows them, in one step.
#[derive(Debug)]
pub(crate) struct HideUnused;

impl Operation for HideUnused {
    fn action(&self) -> &'static ActionDef {
        &HIDE_UNUSED
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let nodes: Vec<_> = selected(session).collect();
        // Hidden, unless every one already hides them.
        let is_hidden =
            (nodes.iter()).any(|&node| graph.node(node).is_some_and(|node| !node.is_hiding_unused));
        let label = if is_hidden {
            n_!("Hide Unused Sockets")
        } else {
            n_!("Show Unused Sockets")
        };
        let at = at(session).to_vec();
        match session.run(label, |document| {
            ops::hide_unused(document, &at, &nodes, is_hidden)
        }) {
            Ok(0) => Outcome::Nothing,
            Ok(_) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!(
                    "the node graph's selection could not hide or show its sockets: {error:?}"
                );
                Outcome::Nothing
            }
        }
    }
}

/// Shows the live previews of the selected nodes, or hides them.
pub(crate) static SHOW_PREVIEWS: ActionDef = ActionDef {
    id: "node-graph.toggle-previews",
    label: n_!("Toggle Node Previews"),
    description: n_!(
        "Shows above the inputs of the selected nodes what their first output of a picture \
        gives, or hides it again when every one of them shows it. The document keeps it for \
        each node."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::H).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 4)),
};

/// Shows the live previews of the selected nodes, or hides them, in one step.
#[derive(Debug)]
pub(crate) struct ShowPreviews;

impl Operation for ShowPreviews {
    fn action(&self) -> &'static ActionDef {
        &SHOW_PREVIEWS
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let nodes: Vec<_> = selected(session).collect();
        // Shown, unless every one that can show one already does.
        let is_shown = (nodes.iter()).any(|&node| {
            graph.node(node).is_some_and(|node| {
                node.kind().preview_output().is_some() && !node.is_showing_preview
            })
        });
        let label = if is_shown {
            n_!("Show Previews")
        } else {
            n_!("Hide Previews")
        };
        let at = at(session).to_vec();
        match session.run(label, |document| {
            ops::show_previews(document, &at, &nodes, is_shown)
        }) {
            Ok(0) => Outcome::Nothing,
            Ok(_) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!(
                    "the node graph's selection could not show or hide its previews: {error:?}"
                );
                Outcome::Nothing
            }
        }
    }
}
