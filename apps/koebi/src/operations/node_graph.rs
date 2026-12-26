//! The Node Graph's operations: what its keys do to the nodes it selects.
//!
//! - **Select All** (A), **Deselect All** (Alt+A) and **Invert Selection** (Ctrl+I): every
//!   node of the graph, as one step of the history. In Object mode, the object of each node
//!   that changes follows it, added as a Shift+box adds them, the active object staying; as
//!   every selection of many objects, only those shown, unlocked and on a page
//!   ([`ops::selectable`]). The Viewport and the Outliner show them. The active node stays
//!   while it is selected; the ids of nodes gone leave the selection.
//! - **Delete** (X, Delete): the selected nodes, in one step ([`ops::remove_nodes`]): an object
//!   as the Viewport deletes it, with what only it uses; any other node alone, its links with
//!   it. The document's output, its pages and their stacks stay, which the document needs, and
//!   the Info editor says so. What went leaves the selection, with its points and its marks.
//! - **Mute** (M): the selected nodes that can be, in one step ([`ops::mute_nodes`], ADR 0034):
//!   muted unless every one already is, then unmuted. A muted node passes its first input of
//!   each output's type through, or gives nothing. The Info editor says why when none of them
//!   can be, and that the others stay as they are beside those muted.
//! - **Toggle Hidden Sockets** (Ctrl+H): the unused sockets of the selected nodes, in one step
//!   ([`ops::show_unused`], ADR 0035): shown unless every one already shows them, then hidden.
//!   Each node keeps it in the document, apart from the bar's switch showing every node's.

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops::{self, OpError, Removal};
use koebi_doc::{Graph, NodeId, Selection, Session};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};

use super::{APPLICATION, Operation, Outcome};
use crate::editors::node_graph::{NODE_GRAPH, is_object, objects_of};

/// Selects every node.
pub(crate) static SELECT_ALL: ActionDef = ActionDef {
    id: "node-graph.select-all",
    label: n_!("Select All"),
    description: n_!(
        "Selects every node; in Object mode, the objects of those that hold one too. The active \
        node stays."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::A)],
    repeats: false,
    when: None,
    hint: None,
};

/// Deselects every node.
pub(crate) static DESELECT_ALL: ActionDef = ActionDef {
    id: "node-graph.deselect-all",
    label: n_!("Deselect All"),
    description: n_!(
        "Deselects every node; in Object mode, the objects of those that hold one too."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::A).with(ModifierKey::Alt)],
    repeats: false,
    when: None,
    hint: None,
};

/// Selects the nodes not selected, and deselects the others.
pub(crate) static SELECT_INVERT: ActionDef = ActionDef {
    id: "node-graph.select-invert",
    label: n_!("Invert Selection"),
    description: n_!(
        "Selects the nodes that are not selected, and deselects those that are; in Object mode, \
        the objects of those that hold one follow them."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::I).primary()],
    repeats: false,
    when: None,
    hint: None,
};

/// What a selection of every node does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// Every node selected.
    All,
    /// None.
    Nothing,
    /// Those not selected, and not those selected.
    Invert,
}

/// Selects every node of the graph, none, or those not selected, as one step.
#[derive(Debug)]
pub(crate) struct SelectNodes {
    action: &'static ActionDef,
    choice: Choice,
}

impl Operation for SelectNodes {
    fn action(&self) -> &'static ActionDef {
        self.action
    }

    /// Allocates nothing: the menus poll it every frame they show.
    fn poll(&self, session: &Session) -> bool {
        if session.owner().is_some() {
            return false;
        }
        let graph = session.document().graph();
        let selected = selected(session).count();
        match self.choice {
            Choice::All => graph.node_count() > selected,
            Choice::Nothing => selected > 0,
            Choice::Invert => graph.node_count() > 0,
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let document = session.document();
        let graph = document.graph();
        let before = session.selection();
        let mut selection = before.clone();
        // The ids of nodes gone, which a deletion elsewhere leaves.
        for &gone in before
            .nodes()
            .iter()
            .filter(|&&node| graph.node(node).is_none())
        {
            selection.deselect_node(gone);
        }
        // Objects follow their nodes where the Viewport selects objects.
        let is_following = objects_of(session).is_some();
        let mut followed = Vec::new();
        for node in graph.nodes() {
            let id = node.id();
            let was = before.contains_node(id);
            let is = match self.choice {
                Choice::All => true,
                Choice::Nothing => false,
                Choice::Invert => !was,
            };
            if is == was {
                continue;
            }
            if is {
                selection.select_node(id);
            } else {
                selection.deselect_node(id);
            }
            if is_following && is_object(graph, id) {
                if !is {
                    selection.deselect(id);
                } else if ops::selectable(document, id) {
                    followed.push(id);
                }
            }
        }
        // The active object stays, as Select All keeps it.
        selection.extend(followed);
        if selection == *session.selection() {
            return Outcome::Nothing;
        }
        match session.select(APPLICATION, selection) {
            Ok(()) => Outcome::Done(None),
            Err(_) => Outcome::Nothing,
        }
    }
}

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
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let nodes: Vec<_> = selected(session).collect();
        let removed = session.run(n_!("Delete"), |document| {
            let removal = ops::remove_nodes(document, &[], &nodes)?;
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

/// Mutes the selected nodes, or unmutes them.
pub(crate) static MUTE: ActionDef = ActionDef {
    id: "node-graph.mute",
    label: n_!("Toggle Mute"),
    description: n_!(
        "Mutes the selected nodes, or unmutes them when every one is: a muted node passes its \
        first input of each output's type through, or gives nothing."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::M)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 6)),
};

/// Mutes the selected nodes that can be, or unmutes them, in one step.
#[derive(Debug)]
pub(crate) struct Mute;

impl Operation for Mute {
    fn action(&self) -> &'static ActionDef {
        &MUTE
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let graph = session.document().graph();
        let (nodes, kept): (Vec<_>, Vec<_>) = selected(session)
            .partition(|&node| graph.node(node).is_some_and(|node| node.kind().can_mute()));
        if nodes.is_empty() {
            return Outcome::Refused(
                tr(
                    "None of the selected nodes can be muted: muting them would change nothing, \
                    they have a visibility of their own, or this version does not know them.",
                )
                .to_owned(),
            );
        }
        // Muted, unless every one already is.
        let muted =
            (nodes.iter()).any(|&node| graph.node(node).is_some_and(|node| !node.is_muted()));
        let label = if muted { n_!("Mute") } else { n_!("Unmute") };
        match session.run(label, |document| {
            ops::mute_nodes(document, &[], &nodes, muted)
        }) {
            Ok(0) => Outcome::Nothing,
            Ok(_) if kept.is_empty() => Outcome::Done(None),
            Ok(_) => Outcome::Done(Some(
                tr("The selected nodes that cannot be muted stay as they are.").to_owned(),
            )),
            Err(error) => {
                koebi_core::warn!("the node graph's selection could not be muted: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// Shows the unused sockets of the selected nodes, or hides them.
pub(crate) static SHOW_UNUSED: ActionDef = ActionDef {
    id: "node-graph.toggle-hidden-sockets",
    label: n_!("Toggle Hidden Sockets"),
    description: n_!(
        "Shows the unused sockets of the selected nodes, those no link uses and no field shows, \
        or hides them again when every one shows them. The document keeps it for each node."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::H).with(ModifierKey::Ctrl)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Shows the unused sockets of the selected nodes, or hides them, in one step.
#[derive(Debug)]
pub(crate) struct ShowUnused;

impl Operation for ShowUnused {
    fn action(&self) -> &'static ActionDef {
        &SHOW_UNUSED
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let graph = session.document().graph();
        let nodes: Vec<_> = selected(session).collect();
        // Shown, unless every one already shows them.
        let is_shown = (nodes.iter())
            .any(|&node| graph.node(node).is_some_and(|node| !node.is_showing_unused));
        let label = if is_shown {
            n_!("Show Unused Sockets")
        } else {
            n_!("Hide Unused Sockets")
        };
        match session.run(label, |document| {
            ops::show_unused(document, &[], &nodes, is_shown)
        }) {
            Ok(0) => Outcome::Nothing,
            Ok(_) => Outcome::Done(None),
            Err(error) => {
                koebi_core::warn!(
                    "the node graph's selection could not show or hide its sockets: {error:?}"
                );
                Outcome::Nothing
            }
        }
    }
}

/// Whether the selected nodes may be edited: some are in the document, and no gesture runs.
fn is_editing(session: &Session) -> bool {
    session.owner().is_none() && selected(session).next().is_some()
}

/// The selected nodes that the document's graph holds.
fn selected(session: &Session) -> impl Iterator<Item = NodeId> + '_ {
    let document = session.document();
    (document.selection().nodes().iter().copied())
        .filter(|&node| document.graph().node(node).is_some())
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
pub(crate) static OPERATIONS: [&dyn Operation; 6] = [
    &SelectNodes {
        action: &SELECT_ALL,
        choice: Choice::All,
    },
    &SelectNodes {
        action: &DESELECT_ALL,
        choice: Choice::Nothing,
    },
    &SelectNodes {
        action: &SELECT_INVERT,
        choice: Choice::Invert,
    },
    &Delete,
    &Mute,
    &ShowUnused,
];
