//! The Node Graph's operations: what its keys do to the nodes it selects, in the graph the
//! Node Graph under the pointer shows (ADR 0036: the edit context's
//! [`node_graph`](koebi_doc::session::EditContext::node_graph)). The selected nodes are those of
//! the selection when they lie in that graph, none otherwise.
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
//!   inside a group its Group Input and Group Output; the Info editor says so. What went leaves
//!   the selection, with its points and its marks.
//! - **Mute** (M): the selected nodes that can be, in one step ([`ops::mute_nodes`], ADR 0034):
//!   muted unless every one already is, then unmuted. A muted node passes its first input of
//!   each output's type through, or gives nothing. The Info editor says why when none of them
//!   can be, and that the others stay as they are beside those muted.
//! - **Toggle Hidden Sockets** (Ctrl+H): the unused sockets of the selected nodes, in one step
//!   ([`ops::show_unused`], ADR 0035): shown unless every one already shows them, then hidden.
//!   Each node keeps it in the document, apart from the bar's switch showing every node's.
//! - **Make Group** (Ctrl+G): the selected nodes that can go into a node group, grouped in one
//!   step ([`ops::group_nodes`]): the group, the document's, is used in their place, and the
//!   document draws the same. The Info editor says why when none can go, when grouping them
//!   would change what the document draws, and that the others stay where they are.
//! - **Ungroup** (Ctrl+Alt+G): the nodes of the selected uses of node groups put back in their
//!   place, in one step ([`ops::ungroup_nodes`]); the Info editor says why when none can be.

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::ops::{self, OpError, Removal};
use koebi_doc::session::RunError;
use koebi_doc::{Document, Graph, GroupId, KindRef, NodeId, Selection, Session};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};

use super::{APPLICATION, Operation, Outcome};
use crate::editors::node_graph::{NODE_GRAPH, is_object, objects_of};
use crate::editors::node_names;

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
        let Some(graph) = graph(session).filter(|_| session.owner().is_none()) else {
            return false;
        };
        let selected = selected(session).count();
        match self.choice {
            Choice::All => graph.node_count() > selected,
            Choice::Nothing => selected > 0,
            Choice::Invert => graph.node_count() > 0,
        }
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let document = session.document();
        let at = at(session);
        let Some(graph) = document.graph_at(at) else {
            return Outcome::Nothing;
        };
        // The nodes of that graph: none selected there when the selection's lie elsewhere.
        let mut selection = session.selection().clone();
        selection.set_node_graph(at);
        let before = selection.clone();
        // The ids of nodes gone, which a deletion elsewhere leaves.
        for &gone in before
            .nodes()
            .iter()
            .filter(|&&node| graph.node(node).is_none())
        {
            selection.deselect_node(gone);
        }
        // Objects follow their nodes where the Viewport selects objects.
        let is_following = objects_of(session, at).is_some();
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
        its links. The document's output, its pages and their stacks stay, and a group's input \
        and output."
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
        let at = at(session).to_vec();
        let removed = session.run(n_!("Delete"), |document| {
            let removal = ops::remove_nodes(document, &at, &nodes)?;
            if let Some(selection) = without_gone(document.selection(), document) {
                document.select(selection, n_!("Select"));
            }
            Ok::<Removal, OpError>(removal)
        });
        let kept = if at.is_empty() {
            tr("The document's output, its pages and their stacks stay: the document needs them.")
        } else {
            tr("The group's input and output stay: the group needs them.")
        };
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
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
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
        let at = at(session).to_vec();
        match session.run(label, |document| {
            ops::mute_nodes(document, &at, &nodes, muted)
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
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let nodes: Vec<_> = selected(session).collect();
        // Shown, unless every one already shows them.
        let is_shown = (nodes.iter())
            .any(|&node| graph.node(node).is_some_and(|node| !node.is_showing_unused));
        let label = if is_shown {
            n_!("Show Unused Sockets")
        } else {
            n_!("Hide Unused Sockets")
        };
        let at = at(session).to_vec();
        match session.run(label, |document| {
            ops::show_unused(document, &at, &nodes, is_shown)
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

/// The address of the graph the operations act in: the one the Node Graph under the pointer
/// shows, or the last one it was over.
fn at(session: &Session) -> &[GroupId] {
    &session.context().node_graph
}

/// The graph the operations act in; `None` once its group went.
fn graph(session: &Session) -> Option<&Graph> {
    session.document().graph_at(at(session))
}

/// The selected nodes that the graph the operations act in holds: none when the selected nodes
/// lie in another graph.
fn selected(session: &Session) -> impl Iterator<Item = NodeId> + '_ {
    let selection = session.selection();
    let graph = graph(session).filter(|_| selection.node_graph() == at(session));
    (selection.nodes().iter().copied())
        .filter(move |&node| graph.is_some_and(|graph| graph.node(node).is_some()))
}

/// `selection` without what names a node `document` no longer holds, when it names one: nodes,
/// of the graph they lie in, objects, Edit mode's points of those objects and Line Mark mode's
/// marks of those strokes, which would feed the operations of those modes otherwise.
fn without_gone(selection: &Selection, document: &Document) -> Option<Selection> {
    let graph = document.graph();
    let is_gone = |node: NodeId| graph.node(node).is_none();
    let nodes = document.graph_at(selection.node_graph());
    let mut kept = selection.clone();
    for &node in (selection.nodes().iter())
        .filter(|&&node| nodes.is_none_or(|nodes| nodes.node(node).is_none()))
    {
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

/// Groups the selected nodes.
pub(crate) static GROUP: ActionDef = ActionDef {
    id: "node-graph.group",
    label: n_!("Make Group"),
    description: n_!(
        "Turns the selected nodes into a node group used in their place: the links crossing \
        their edge cross the group's sockets, and the document draws the same."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::G).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Groups the selected nodes that can go into a node group, in one step.
#[derive(Debug)]
pub(crate) struct Group;

impl Operation for Group {
    fn action(&self) -> &'static ActionDef {
        &GROUP
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let (nodes, kept): (Vec<_>, Vec<_>) =
            selected(session).partition(|&node| ops::can_group(graph, node));
        if nodes.is_empty() {
            return Outcome::Refused(
                tr(
                    "None of the selected nodes can go into a group: objects, what they feed and \
                    the stacks pages and objects hold stay where they are.",
                )
                .to_owned(),
            );
        }
        let at = at(session).to_vec();
        match session.run(n_!("Make Group"), |document| {
            ops::group_nodes(document, &at, &nodes, node_names::GROUP)
        }) {
            Ok(_) if kept.is_empty() => Outcome::Done(None),
            Ok(_) => Outcome::Done(Some(
                tr("The selected nodes that cannot go into a group stay where they are.")
                    .to_owned(),
            )),
            Err(RunError::Failed(OpError::Inexact)) => Outcome::Refused(
                tr(
                    "These nodes cannot be grouped: a node outside them lies between two of them, \
                    and the group would close a cycle.",
                )
                .to_owned(),
            ),
            Err(RunError::Failed(OpError::NestedGroups(_))) => nested(),
            Err(error) => {
                koebi_core::warn!("the node graph's selection could not be grouped: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// Ungroups the selected uses of node groups.
pub(crate) static UNGROUP: ActionDef = ActionDef {
    id: "node-graph.ungroup",
    label: n_!("Ungroup"),
    description: n_!(
        "Puts the nodes of the selected group nodes back in their place, linked as they were \
        inside; the document draws the same."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::G).primary().with(ModifierKey::Alt)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 4)),
};

/// Puts the nodes of the selected uses of node groups back in their place, in one step.
#[derive(Debug)]
pub(crate) struct Ungroup;

impl Operation for Ungroup {
    fn action(&self) -> &'static ActionDef {
        &UNGROUP
    }

    fn poll(&self, session: &Session) -> bool {
        is_editing(session)
    }

    fn run(&self, session: &mut Session) -> Outcome {
        let Some(graph) = graph(session) else {
            return Outcome::Nothing;
        };
        let uses: Vec<_> = selected(session)
            .filter(|&node| {
                graph
                    .node(node)
                    .is_some_and(|node| matches!(node.kind(), KindRef::Group { .. }))
            })
            .collect();
        let none =
            || Outcome::Refused(tr("None of the selected nodes uses a node group.").to_owned());
        if uses.is_empty() {
            return none();
        }
        let at = at(session).to_vec();
        match session.run(n_!("Ungroup"), |document| {
            ops::ungroup_nodes(document, &at, &uses)
        }) {
            Ok(_) => Outcome::Done(None),
            Err(RunError::Failed(OpError::NothingToUngroup)) => none(),
            Err(RunError::Failed(OpError::Inexact)) => Outcome::Refused(
                tr(
                    "Ungrouping would change what the document draws: the group node is muted, a \
                    cycle runs through it, or its group holds what only a file puts in one.",
                )
                .to_owned(),
            ),
            Err(RunError::Failed(OpError::NestedGroups(_))) => nested(),
            Err(error) => {
                koebi_core::warn!("the node graph's selection could not be ungrouped: {error:?}");
                Outcome::Nothing
            }
        }
    }
}

/// Why nodes inside groups defined inside groups are neither grouped nor ungrouped.
fn nested() -> Outcome {
    Outcome::Refused(
        tr(
            "Groups defined inside groups, which only files hold, can be neither grouped nor \
            ungrouped.",
        )
        .to_owned(),
    )
}

/// The Node Graph's operations.
pub(crate) static OPERATIONS: [&dyn Operation; 8] = [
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
    &Group,
    &Ungroup,
];
