//! Selecting the Node Graph's nodes (#405), as the Viewport's Select tool does objects
//! ([`crate::tools::select`]), through actions of the `node-graph` context; and where a drag
//! from the canvas goes: a box from nothing, a move from a node ([`super::moving`]), a link from a
//! socket ([`super::linking`]).
//!
//! - **A click** on a node selects it alone, active; on a node already selected, it makes it
//!   active and keeps the others, so that the active node of a selection can be chosen. On
//!   nothing, it deselects every node.
//! - **Shift+click** toggles: selects a node, makes a selected one active, deselects the active
//!   one ([`Selection::toggle_node`]); on nothing, it changes nothing.
//! - **A drag from the canvas** draws a box: releasing selects the nodes it crosses, the others
//!   deselected; **Shift+drag** adds them to the selection, wherever it starts. The active node
//!   stays.
//! - **Objects follow** (ADR 0032) in Object mode: a click on an object's node clicks its object
//!   as the Viewport's does, and a box selects the objects among the nodes it crosses, so the
//!   Viewport and the Outliner show them. What holds no object leaves the objects as they are,
//!   and so do Edit and Line Mark modes, whose objects are being edited.
//!
//! The selection is the session's, kept apart from the objects' ([`Selection::nodes`]): every
//! Node Graph editor showing the graph its nodes lie in shows it ([`Selection::node_graph`]).
//! Selecting in another graph's editor replaces them; objects follow only in the document's
//! top graph, which alone holds them. Clicks and drags on a node's fields stay theirs.

use koebi_core::input::{ModifierKey, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Family, Graph, GroupId, KindRef, Mode, NodeId, Selection, Session};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, ButtonTrigger, Drag as DragTrigger, Hint, Shortcut};
use koebi_ui::{OperationEnd, PointerButton, Ui, VirtualCursor};

use super::linking::{self, Wiring};
use super::moving::{self, Move};
use super::node::Socket;
use super::style::Style;
use super::{NODE_GRAPH, View};
use crate::editors::pointer::Follow;
use crate::tools::select::{boxed, clicked};

/// Selects the node under the pointer.
pub(crate) static CLICK: ActionDef = ActionDef {
    id: "node-graph.select",
    label: n_!("Select"),
    description: n_!(
        "Selects the node under the pointer alone, or makes a selected node active; over nothing, \
        deselects every node."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 1)),
};

/// Adds the node under the pointer to the selection, or takes it away.
pub(crate) static EXTEND: ActionDef = ActionDef {
    id: "node-graph.select-extend",
    label: n_!("Extend Selection"),
    description: n_!(
        "Selects the node under the pointer too, makes it active when it is selected, or \
        deselects it when it is the active one."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 2)),
};

/// Links a socket, moves the selected nodes, or draws a selection box, from where the drag
/// starts.
pub(crate) static DRAG: ActionDef = ActionDef {
    id: "node-graph.drag",
    label: n_!("Link, Move or Box Select"),
    description: n_!(
        "From a socket, draws a link to another; from a node, moves the selected nodes with it; \
        from the canvas, draws a box that selects the nodes it crosses."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::button(
        MouseButton::Left,
        ButtonTrigger::Drag(DragTrigger::ANY),
    )],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 3)),
};

/// Draws a selection box that adds to the selection.
pub(crate) static DRAG_EXTEND: ActionDef = ActionDef {
    id: "node-graph.drag-extend",
    label: n_!("Extend with a Box"),
    description: n_!("Draws a box that adds the nodes it crosses to the selection."),
    context: NODE_GRAPH,
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Drag(DragTrigger::ANY))
            .with(ModifierKey::Shift),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 4)),
};

/// What an editor's selecting, moving and linking keep from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Selecting {
    /// Where the primary button went down over the canvas, for a click or a drag to come.
    press: Option<Press>,
    /// The drag in progress.
    drag: Option<Drag>,
    /// What a move holds.
    pub(super) held: moving::Held,
    /// The nodes a box crosses.
    boxed: Vec<NodeId>,
    /// The objects among the nodes a box crosses.
    boxed_objects: Vec<NodeId>,
}

/// A press of the primary button over the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Press {
    /// Where, in the editor's units.
    at: Vec2,
    /// The node under it.
    node: Option<NodeId>,
    /// The socket under it, which comes before its node for a drag.
    socket: Option<Socket>,
}

/// A drag in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    /// A selection box from `from` to `to`, in the editor's units, adding to the selection when
    /// `is_extending`.
    Box {
        from: Vec2,
        to: Vec2,
        is_extending: bool,
    },
    /// A move of the nodes held, following the pointer.
    Move(Move),
    /// A link dragged from a socket.
    Link(Wiring),
}

impl Selecting {
    /// Whether a drag is in progress.
    pub(super) const fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The selection box being drawn, in the editor's units.
    pub(super) fn selection_box(&self) -> Option<Rect> {
        match self.drag {
            Some(Drag::Box { from, to, .. }) => {
                Some(Rect::from_min_max(from.min(to), from.max(to)))
            }
            _ => None,
        }
    }

    /// The cursor a move draws, wrapped in the canvas.
    pub(super) fn move_cursor(&self) -> Option<VirtualCursor> {
        match &self.drag {
            Some(Drag::Move(moving)) => Some(moving.cursor()),
            _ => None,
        }
    }

    /// The link being dragged.
    pub(super) const fn wiring(&self) -> Option<&Wiring> {
        match &self.drag {
            Some(Drag::Link(wiring)) => Some(wiring),
            _ => None,
        }
    }

    /// Makes `moving`, a node being added ([`super::adding`]), the drag in progress.
    pub(super) fn start_move(&mut self, moving: Move) {
        self.press = None;
        self.drag = Some(Drag::Move(moving));
    }

    /// Ends what is in progress, everything back: another document shows.
    pub(super) fn stop(&mut self, session: &mut Session, owner: Owner) {
        self.press = None;
        if let Some(Drag::Move(_)) = self.drag.take() {
            session.cancel(owner);
        }
    }
}

/// Selects, moves and links the nodes of the view of `view` in the editor's `rect` this frame,
/// for the session's `owner`, as the actions triggered and the pointer ask.
pub(super) fn update(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    (rect, style): (Rect, &Style),
) {
    // A drag in progress takes the pointer until it ends.
    if let Some(drag) = view.selecting.drag.take() {
        view.selecting.drag = dragged(ui, view, (session, owner), (rect, style), drag);
        return;
    }
    // A press: what lies under it, for a click or a drag to come.
    if let Some(at) = ui
        .press_position()
        .filter(|at| rect.contains(*at) && ui.pointer_is_free())
    {
        let point = to_graph(view, rect, at);
        let socket = linking::socket_at(ui, view, session, point, style);
        // A socket's node, even where the socket stands out of it.
        let node = socket
            .map(|socket| socket.node())
            .or_else(|| view.shapes.node_at(point, view.selection(session)));
        view.selecting.press = Some(Press { at, node, socket });
    }
    // The press dragged: a link from the socket it found, the selection moving with its node,
    // or a box.
    let is_extending_box = ui.triggered(&DRAG_EXTEND);
    if (is_extending_box || ui.triggered(&DRAG))
        && let Some(press) = view.selecting.press.take()
    {
        let pointer = ui.pointer().unwrap_or(press.at);
        // Another editor's gesture keeps the selection and the links as they are.
        let is_busy = session.owner().is_some_and(|holder| holder != owner);
        view.selecting.drag = match (press.socket, press.node) {
            _ if is_extending_box => (!is_busy).then_some(Drag::Box {
                from: press.at,
                to: pointer,
                is_extending: true,
            }),
            (Some(socket), _) => {
                let end = to_graph(view, rect, press.at);
                (linking::begin(socket, (view, session), end).filter(|_| !is_busy))
                    .and_then(|wiring| linking::wired(ui, view, session, (rect, style), wiring))
                    .map(Drag::Link)
            }
            (None, Some(node)) => {
                let follow = Follow::dragged(press.at, pointer);
                moving::begin(view, (session, owner), Some(node), follow, false).map(Drag::Move)
            }
            (None, None) => (!is_busy).then_some(Drag::Box {
                from: press.at,
                to: pointer,
                is_extending: false,
            }),
        };
        if view.selecting.drag.is_some() {
            ui.hold_pointer();
        }
        return;
    }
    // G, over the canvas: the selected nodes follow the pointer.
    if ui.triggered(&moving::MOVE)
        && let Some(at) = ui.pointer().filter(|at| rect.contains(*at))
    {
        // Followed from this frame on: what the pointer did before does not count.
        view.selecting.drag = moving::begin(view, (session, owner), None, Follow::new(at), true)
            .and_then(|moving| moving::moved(ui, view, (session, owner), rect, moving))
            .map(Drag::Move);
        return;
    }
    // A click: what the press found, or what lies under the pointer. A press that neither a
    // click nor a drag answered (a field took it) ends with its button.
    let is_extending = ui.triggered(&EXTEND);
    let is_clicked = is_extending || ui.triggered(&CLICK);
    let press = if is_clicked || !ui.input().is_button_down(PointerButton::Primary) {
        view.selecting.press.take()
    } else {
        None
    };
    if !is_clicked {
        return;
    }
    let node = match press {
        Some(press) => press.node,
        None => ui.pointer().filter(|at| rect.contains(*at)).and_then(|at| {
            view.shapes
                .node_at(to_graph(view, rect, at), view.selection(session))
        }),
    };
    let mut selection = view.own_selection(session);
    clicked_node(
        &mut selection,
        objects_of(session, &view.path),
        node,
        is_extending,
    );
    change(session, owner, selection);
}

/// Keeps `drag` going this frame; `None` once it ended.
fn dragged(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    (rect, style): (Rect, &Style),
    drag: Drag,
) -> Option<Drag> {
    let is_held = ui.input().is_button_down(PointerButton::Primary);
    match drag {
        Drag::Box {
            from,
            to,
            is_extending,
        } => {
            // The release ends a drag without asking for the operation's keys: they would hold
            // the keyboard in the next frame.
            let end = if is_held { ui.operation() } else { None };
            let to = ui.pointer().unwrap_or(to);
            if end == Some(OperationEnd::Cancelled) {
                return None;
            }
            if is_held && end.is_none() {
                ui.hold_pointer();
                return Some(Drag::Box {
                    from,
                    to,
                    is_extending,
                });
            }
            let corners = (to_graph(view, rect, from), to_graph(view, rect, to));
            let crossed = Rect::from_min_max(corners.0.min(corners.1), corners.0.max(corners.1));
            let selecting = &mut view.selecting;
            view.shapes.crossing(crossed, &mut selecting.boxed);
            selecting.boxed_objects.clear();
            if let Some(graph) = objects_of(session, &view.path) {
                // As every selection of many objects: those shown, unlocked, on a page.
                let document = session.document();
                selecting
                    .boxed_objects
                    .extend((selecting.boxed.iter().copied()).filter(|&node| {
                        is_object(graph, node) && koebi_doc::ops::selectable(document, node)
                    }));
            }
            let mut selection = session.selection().clone();
            selection.set_node_graph(&view.path);
            boxed_nodes(&mut selection, &selecting.boxed, is_extending);
            if !selecting.boxed_objects.is_empty() {
                boxed(&mut selection, &selecting.boxed_objects, is_extending);
            }
            change(session, owner, selection);
            None
        }
        Drag::Move(moving) => {
            moving::moved(ui, view, (session, owner), rect, moving).map(Drag::Move)
        }
        Drag::Link(wiring) => {
            linking::wired(ui, view, session, (rect, style), wiring).map(Drag::Link)
        }
    }
}

/// What a click on `node` (or on nothing) does to `selection`, Shift held when `is_extending`:
/// the node alone selected and active, made active when selected, or toggled; nothing
/// deselects every node. Where objects follow their nodes, in `objects`' graph, an object's
/// node clicks its object as the Viewport does, or under Shift selects it, active, or deselects
/// it as the node.
pub(super) fn clicked_node(
    selection: &mut Selection,
    objects: Option<&Graph>,
    node: Option<NodeId>,
    is_extending: bool,
) {
    match (node, is_extending) {
        (Some(node), true) => selection.toggle_node(node),
        (Some(node), false) if selection.contains_node(node) => {
            selection.set_active_node(Some(node));
        }
        (Some(node), false) => {
            selection.clear_nodes();
            selection.select_node(node);
            selection.set_active_node(Some(node));
        }
        (None, false) => selection.clear_nodes(),
        (None, true) => {}
    }
    let Some(object) = node.filter(|&node| objects.is_some_and(|graph| is_object(graph, node)))
    else {
        return;
    };
    if !is_extending {
        clicked(selection, Some(object), false);
    } else if selection.contains_node(object) {
        // Shift: the object as its node ends up, selected and active or not at all, whatever
        // it was.
        selection.select(object);
    } else {
        selection.deselect(object);
    }
}

/// What a box crossing `crossed` does to the nodes of `selection`: those alone, or added to it
/// when `is_extending`. The active node stays when it is still selected.
fn boxed_nodes(selection: &mut Selection, crossed: &[NodeId], is_extending: bool) {
    let active = selection.active_node();
    if !is_extending {
        selection.clear_nodes();
    }
    for &node in crossed {
        selection.select_node(node);
    }
    selection.set_active_node(active);
}

/// The graph whose objects follow their nodes in `session` when nodes of the graph at `path`
/// are selected: the document's, in Object mode only, where the Viewport selects objects, and
/// for nodes of the top graph only, which alone holds objects (ADR 0036). In Edit and Line Mark
/// modes, the objects edited, their points and their marks stay as they are.
pub(crate) fn objects_of<'a>(session: &'a Session, path: &[GroupId]) -> Option<&'a Graph> {
    (session.mode() == Mode::Object && path.is_empty()).then(|| session.document().graph())
}

/// Whether `node` of `graph` is an object's: a path, a group or an instance.
pub(crate) fn is_object(graph: &Graph, node: NodeId) -> bool {
    graph.node(node).is_some_and(
        |node| matches!(node.kind(), KindRef::Static(kind) if kind.family == Family::Object),
    )
}

/// Makes `selection` the session's, as `owner`'s step.
pub(super) fn change(session: &mut Session, owner: Owner, selection: Selection) {
    // Another editor's gesture keeps the selection as it is.
    if session.select(owner, selection).is_err() {
        koebi_core::debug!("a selection waits for another editor's change");
    }
}

/// The point of the graph under `at`, in the editor's units, in graph units.
pub(super) fn to_graph(view: &View, rect: Rect, at: Vec2) -> Vec2 {
    let point = view.camera.document(rect, at);
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a point of the graph on screen, which f32 holds"
    )]
    Vec2::new(point.x as f32, point.y as f32)
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds::float;
    use koebi_doc::ops::{Shape, add_shape, new_document};
    use koebi_geom::Vector;

    use super::*;

    #[test]
    fn a_click_selects_a_node_alone_and_an_objects_node_its_object() {
        let (mut document, page) = new_document().expect("a document");
        let square = add_shape(
            &mut document,
            page.stack,
            Shape::Rectangle(Vector::new(4.0, 2.0)),
        )
        .expect("a shape");
        let number = document.add_node(float::KIND).expect("a node");
        let graph = document.graph();
        assert!(is_object(graph, square));
        assert!(!is_object(graph, number));
        let mut selection = Selection::default();
        clicked_node(&mut selection, Some(graph), Some(number), false);
        assert_eq!(selection.nodes(), [number]);
        assert_eq!(selection.active_node(), Some(number));
        assert_eq!(selection.objects(), []);
        // The object's node: it alone among the nodes, its object selected and active.
        clicked_node(&mut selection, Some(graph), Some(square), false);
        assert_eq!(selection.nodes(), [square]);
        assert_eq!(selection.objects(), [square]);
        assert_eq!(selection.active(), Some(square));
        // Shift+click adds a node; the objects stay.
        clicked_node(&mut selection, Some(graph), Some(number), true);
        assert_eq!(selection.active_node(), Some(number));
        assert_eq!(selection.objects(), [square]);
        // A click on a selected node makes it active, the others kept.
        clicked_node(&mut selection, Some(graph), Some(square), false);
        assert_eq!(selection.active_node(), Some(square));
        assert_eq!(selection.nodes().len(), 2);
        // Shift+click on the active object's node deselects both; again, selects both, active,
        // whatever the object was.
        clicked_node(&mut selection, Some(graph), Some(square), true);
        assert!(!selection.contains_node(square));
        assert_eq!(selection.objects(), []);
        selection.select(square);
        selection.set_active(None);
        clicked_node(&mut selection, Some(graph), Some(square), true);
        assert_eq!(selection.active_node(), Some(square));
        assert_eq!(selection.active(), Some(square));
        // Nothing: every node deselected.
        clicked_node(&mut selection, Some(graph), None, false);
        assert_eq!(selection.nodes(), []);
    }

    #[test]
    fn boxes_select_the_nodes_they_cross_keeping_the_active_node() {
        let (a, b, c) = (NodeId(1), NodeId(2), NodeId(3));
        let mut selection = Selection::default();
        selection.select_node(a);
        selection.set_active_node(Some(a));
        boxed_nodes(&mut selection, &[b, c], false);
        assert_eq!(selection.nodes(), [b, c]);
        assert_eq!(selection.active_node(), None);
        selection.set_active_node(Some(c));
        boxed_nodes(&mut selection, &[a], true);
        assert_eq!(selection.nodes(), [a, b, c]);
        assert_eq!(selection.active_node(), Some(c));
    }
}
