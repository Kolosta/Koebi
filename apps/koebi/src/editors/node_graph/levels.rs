//! Node groups entered and left (ADR 0036): a Node Graph shows the graph at an address, the
//! document's top graph or a group's, reached through the uses of groups it entered.
//!
//! - **Tab** on the active node, a use of a group, enters its group's graph, nothing selected
//!   inside. Tab on another node, or **Ctrl+Tab**, leaves the group shown for the graph around
//!   it, the use it left selected alone and active. Each is a step of the selection.
//! - **The breadcrumb**, at the left of the editor's bar inside a group, names the uses entered
//!   from the document's graph: a click on one goes back to its level.
//! - **Each level keeps its camera:** leaving gives the graph around the camera it had, and a
//!   graph entered again shows as it was left. One entered for the first time is framed.
//! - **A use or a group gone** (undone, removed) brings the editor back to the deepest level
//!   still there, checked whenever the document changes; another document shows its top graph.
//! - **Where operations act:** while the pointer is over a Node Graph, or its context menu is
//!   open, the session's edit context names the graph it shows, which the Node Graph's
//!   operations act in.

use koebi_core::input::{Key, ModifierKey};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Document, Graph, GroupId, NodeId, Selection, Session, ops};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{BarLayout, Button, Ui, WidgetId};

use super::node::Shapes;
use super::rows::title;
use super::select::change;
use super::{CRUMBS, NODE_GRAPH, View};
use crate::editors::navigation::Camera;

/// Enters the active node's group, or leaves the group shown.
pub(crate) static EDIT_GROUP: ActionDef = ActionDef {
    id: "node-graph.edit-group",
    label: n_!("Edit Group"),
    description: n_!(
        "Enters the node group the active node uses, nothing selected inside; on another node, \
        leaves the group shown for the graph around it."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::Tab)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 5)),
};

/// Leaves the group shown.
pub(crate) static EXIT_GROUP: ActionDef = ActionDef {
    id: "node-graph.exit-group",
    label: n_!("Exit Group"),
    description: n_!(
        "Leaves the node group shown for the graph around it, the use it left selected alone and \
        active."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::Tab).with(ModifierKey::Ctrl)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Navigate, 4)),
};

/// What a Node Graph shows selected of a graph other than the selected nodes'.
static NO_SELECTION: Selection = Selection::NONE;

impl View {
    /// The address of the graph it shows (ADR 0036): empty for the document's top graph.
    #[cfg(test)]
    pub(crate) fn path(&self) -> &[GroupId] {
        &self.path
    }

    /// The graph it shows of `document`: the one at its address, which [`check`] keeps.
    pub(super) fn graph<'a>(&self, document: &'a Document) -> &'a Graph {
        document
            .graph_at(&self.path)
            .unwrap_or_else(|| document.graph())
    }

    /// Whether the graph it shows of `document` is the top graph ([`View::graph`]), whose
    /// object inputs refer to objects (ADR 0042).
    pub(super) fn is_top(&self, document: &Document) -> bool {
        self.path.is_empty() || document.graph_at(&self.path).is_none()
    }

    /// What it shows selected of `session`: the selection when its nodes lie in the graph it
    /// shows, else none.
    pub(super) fn selection<'a>(&self, session: &'a Session) -> &'a Selection {
        let selection = session.selection();
        if selection.node_graph() == self.path {
            selection
        } else {
            &NO_SELECTION
        }
    }

    /// The selection of `session`, its nodes those of the graph it shows: the session's, when
    /// they lie there, else none of them, to change as a click or a box does.
    pub(super) fn own_selection(&self, session: &Session) -> Selection {
        let mut selection = session.selection().clone();
        selection.set_node_graph(&self.path);
        selection
    }

    /// Another graph shows: its nodes are laid out anew, and what was in progress over the
    /// last one ends, as for another document.
    pub(super) fn reset_level(&mut self, session: &mut Session, owner: Owner) {
        self.shapes = Shapes::default();
        self.pictures.forget();
        self.navigation.stop();
        self.selecting.stop(session, owner);
        self.cutting.stop();
        self.fields.stop();
        self.context.stop();
        self.adding.stop();
        self.tip = None;
    }
}

/// A use of a node group a Node Graph entered.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Level {
    /// The use, a node of the graph around.
    pub(super) user: NodeId,
    /// Where it leads: the address of its group's graph ([`ops::entered`]).
    pub(super) path: Vec<GroupId>,
    /// The camera the graph around had, given back when the editor leaves.
    around: Camera,
}

/// Keeps the levels `view` entered those `document` still has, when it changed since they were
/// last checked: the deepest level still there shows, with the camera it had.
pub(super) fn check(view: &mut View, session: &mut Session, owner: Owner) {
    let document = session.document();
    let revision = document.revision();
    if view.checked == Some(revision) {
        return;
    }
    view.checked = Some(revision);
    let kept = kept(document, &view.trail);
    if kept == view.trail.len() {
        return;
    }
    while view.trail.len() > kept {
        leave_one(view);
    }
    view.reset_level(session, owner);
}

/// How many of `trail`'s levels `document` still leads through, from the top: each use still
/// leads where it led ([`ops::entered_group`], which makes no address).
fn kept(document: &Document, trail: &[Level]) -> usize {
    let mut around: &[GroupId] = &[];
    for (depth, level) in trail.iter().enumerate() {
        let leads = ops::entered_group(document, around, level.user)
            .is_some_and(|(kept, id)| level.path.split_last() == Some((&id, &around[..kept])));
        if !leads {
            return depth;
        }
        around = &level.path;
    }
    trail.len()
}

/// Enters or leaves groups as Tab and Ctrl+Tab ask, with the pointer over the editor's `rect`;
/// names its graph there as the one the Node Graph's operations act in.
pub(super) fn update(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    rect: Rect,
) {
    if !ui.pointer().is_some_and(|pointer| rect.contains(pointer)) {
        return;
    }
    if session.owner().is_none() {
        if ui.triggered(&EXIT_GROUP) {
            leave_to(view, (session, owner), view.trail.len().saturating_sub(1));
        } else if ui.triggered(&EDIT_GROUP) {
            let active = view.selection(session).active_node();
            let entered = active
                .and_then(|user| Some((user, ops::entered(session.document(), &view.path, user)?)));
            match entered {
                Some((user, path)) => enter(view, (session, owner), user, path),
                None => leave_to(view, (session, owner), view.trail.len().saturating_sub(1)),
            }
        }
    }
    if session.context().node_graph != view.path {
        session.context_mut().node_graph.clone_from(&view.path);
    }
}

/// Enters the use `user` of the graph shown, which leads to the graph at `path`: nothing is
/// selected there, as `owner`'s step.
fn enter(
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    user: NodeId,
    path: Vec<GroupId>,
) {
    view.path.clone_from(&path);
    view.trail.push(Level {
        user,
        path,
        around: view.camera,
    });
    match view.cameras.iter().find(|(path, _)| *path == view.path) {
        Some(&(_, camera)) => {
            view.camera = camera;
            view.is_framed = true;
        }
        None => view.is_framed = false,
    }
    view.reset_level(session, owner);
    let mut selection = session.selection().clone();
    selection.set_node_graph(&view.path);
    change(session, owner, selection);
}

/// Leaves the levels deeper than `depth`, back to the graph shown there, the use left at that
/// depth selected alone and active, as `owner`'s step. Nothing at the top already.
fn leave_to(view: &mut View, (session, owner): (&mut Session, Owner), depth: usize) {
    let Some(user) = view.trail.get(depth).map(|level| level.user) else {
        return;
    };
    while view.trail.len() > depth {
        leave_one(view);
    }
    view.reset_level(session, owner);
    let mut selection = session.selection().clone();
    selection.set_node_graph(&view.path);
    selection.clear_nodes();
    selection.select_node(user);
    selection.set_active_node(Some(user));
    change(session, owner, selection);
}

/// Leaves the deepest level: its camera kept for when it is entered again, the graph around
/// shown with the camera it had.
fn leave_one(view: &mut View) {
    let Some(level) = view.trail.pop() else {
        return;
    };
    match view
        .cameras
        .iter_mut()
        .find(|(path, _)| *path == level.path)
    {
        Some((_, camera)) => *camera = view.camera,
        None => view.cameras.push((level.path, view.camera)),
    }
    view.camera = level.around;
    view.is_framed = true;
    view.path.clear();
    if let Some(around) = view.trail.last() {
        view.path.extend_from_slice(&around.path);
    }
}

/// The breadcrumb, from the left of `bar`, inside a group: the document's graph, then each use
/// entered, the deepest one pressed. A click on another goes back to its level.
pub(super) fn breadcrumb(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    (session, owner): (&mut Session, Owner),
) {
    if view.trail.is_empty() {
        return;
    }
    let id = id.with(CRUMBS);
    let icon = ui.styles().icon.size;
    let color = ui.styles().text.secondary;
    let mut chosen = None;
    let document = session.document();
    let mut around: &[GroupId] = &[];
    for depth in 0..=view.trail.len() {
        let is_current = depth == view.trail.len();
        let label = match depth.checked_sub(1).map(|at| &view.trail[at]) {
            None => tr("Document"),
            Some(level) => (document.graph_at(around))
                .and_then(|graph| graph.node(level.user))
                .map_or("", title),
        };
        if let Some(level) = depth.checked_sub(1).map(|at| &view.trail[at]) {
            around = &level.path;
            let rect = bar.left(icon);
            let at = Rect::from_center_size(rect.center(), Vec2::splat(icon));
            ui.icon(at, koebi_icons::interface::CHEVRON_RIGHT, color);
        }
        let button = Button::new(id.with(depth as u64))
            .label(label)
            .selected(is_current);
        let rect = bar.left(button.size(ui).x);
        if button.show(ui, rect).clicked && !is_current {
            chosen = Some(depth);
        }
    }
    if let Some(depth) = chosen
        && session.owner().is_none()
    {
        leave_to(view, (session, owner), depth);
        // The graph, drawn before the bar, shows the level on the next frame.
        ui.request_redraw_after(core::time::Duration::ZERO);
    }
}
