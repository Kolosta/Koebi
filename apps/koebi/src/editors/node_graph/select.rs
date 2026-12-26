//! Selecting and moving the Node Graph's nodes (#405), as the Viewport's Select tool does
//! objects ([`crate::tools::select`]), through actions of the `node-graph` context:
//!
//! - **A click** on a node selects it alone, active; on a node already selected, it makes it
//!   active and keeps the others, so that the active node of a selection can be chosen. On
//!   nothing, it deselects every node.
//! - **Shift+click** toggles: selects a node, makes a selected one active, deselects the active
//!   one ([`Selection::toggle_node`]); on nothing, it changes nothing.
//! - **A drag from a node** moves the selected nodes with it, the node selected first when it is
//!   not; **G** moves them with the pointer until a click or Enter. The pointer wraps in the
//!   canvas and goes a tenth as far under Shift ([`Follow`]); Escape or the right button puts
//!   everything back. A move places the nodes it moves (ADR 0028, *Placement*): one undo step,
//!   *Move Nodes*, which holds the selection the drag made.
//! - **A drag from the canvas** draws a box: releasing selects the nodes it crosses, the others
//!   deselected; **Shift+drag** adds them to the selection. The active node stays.
//! - **Objects follow** (ADR 0032) in Object mode: a click on an object's node clicks its object
//!   as the Viewport's does, and a box selects the objects among the nodes it crosses, so the
//!   Viewport and the Outliner show them. What holds no object leaves the objects as they are,
//!   and so do Edit and Line Mark modes, whose objects are being edited.
//!
//! The selection is the session's, kept apart from the objects' ([`Selection::nodes`]): every
//! Node Graph editor shows it. Clicks and drags on a node's fields stay theirs.

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Family, Graph, KindRef, Mode, NodeId, Selection, Session, ops};
use koebi_geom::{Point, Vector};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, ButtonTrigger, Drag as DragTrigger, Hint, Shortcut};
use koebi_ui::{OperationEnd, PointerButton, Ui, VirtualCursor};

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

/// Moves the selected nodes, or draws a selection box, from where the drag starts.
pub(crate) static DRAG: ActionDef = ActionDef {
    id: "node-graph.drag",
    label: n_!("Move or Box Select"),
    description: n_!(
        "From a node, moves the selected nodes with it; from the canvas, draws a box that selects \
        the nodes it crosses."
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

/// Moves the selected nodes with the pointer until a click.
pub(crate) static MOVE: ActionDef = ActionDef {
    id: "node-graph.move",
    label: n_!("Move"),
    description: n_!(
        "Moves the selected nodes with the pointer until a click or Enter; Escape or the right \
        button puts them back."
    ),
    context: NODE_GRAPH,
    defaults: &[Shortcut::key(Key::G)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// The name of a move's undo step.
const MOVE_NODES: &str = n_!("Move Nodes");

/// What an editor's selecting and moving keep from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Selecting {
    /// Where the primary button went down over the canvas, for a click or a drag to come.
    press: Option<Press>,
    /// The drag in progress.
    drag: Option<Drag>,
    /// The nodes a move holds, each with where it began, in graph units.
    held: Vec<(NodeId, Point)>,
    /// Where a move puts them, asked of the document each frame it moves.
    places: Vec<(NodeId, Option<Point>)>,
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
    /// A move of the nodes held, following the pointer: `is_modal` for G, which goes on until a
    /// click; `moved` is the motion applied last, in the editor's units.
    Move {
        follow: Follow,
        is_modal: bool,
        moved: Vec2,
    },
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
        match self.drag {
            Some(Drag::Move { follow, .. }) => Some(follow.cursor()),
            _ => None,
        }
    }

    /// Ends what is in progress, everything back: another document shows.
    pub(super) fn stop(&mut self, session: &mut Session, owner: Owner) {
        self.press = None;
        if let Some(Drag::Move { .. }) = self.drag.take() {
            session.cancel(owner);
        }
    }
}

/// Selects and moves the nodes of the view of `view` in the editor's `rect` this frame, for the
/// session's `owner`, as the actions triggered and the pointer ask.
pub(super) fn update(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    rect: Rect,
) {
    // A drag in progress takes the pointer until it ends.
    if let Some(drag) = view.selecting.drag.take() {
        view.selecting.drag = dragged(ui, view, (session, owner), rect, drag);
        return;
    }
    // A press: what lies under it, for a click or a drag to come.
    if let Some(at) = ui
        .press_position()
        .filter(|at| rect.contains(*at) && ui.pointer_is_free())
    {
        let node = view
            .shapes
            .node_at(to_graph(view, rect, at), session.selection());
        view.selecting.press = Some(Press { at, node });
    }
    // The press dragged: the selection moves with the node it found, or a box starts.
    let is_extending_box = ui.triggered(&DRAG_EXTEND);
    if (is_extending_box || ui.triggered(&DRAG))
        && let Some(press) = view.selecting.press.take()
    {
        let pointer = ui.pointer().unwrap_or(press.at);
        view.selecting.drag = match press.node.filter(|_| !is_extending_box) {
            Some(node) => {
                let follow = Follow::dragged(press.at, pointer);
                begin_move(view, (session, owner), Some(node), follow, false)
            }
            // Another editor's gesture keeps the selection as it is: no box to draw.
            None if session.owner().is_some_and(|holder| holder != owner) => None,
            None => Some(Drag::Box {
                from: press.at,
                to: pointer,
                is_extending: is_extending_box,
            }),
        };
        if view.selecting.drag.is_some() {
            ui.hold_pointer();
        }
        return;
    }
    // G, over the canvas: the selected nodes follow the pointer.
    if ui.triggered(&MOVE)
        && let Some(at) = ui.pointer().filter(|at| rect.contains(*at))
    {
        // Followed from this frame on: what the pointer did before does not count.
        view.selecting.drag = begin_move(view, (session, owner), None, Follow::new(at), true)
            .and_then(|drag| dragged(ui, view, (session, owner), rect, drag));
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
                .node_at(to_graph(view, rect, at), session.selection())
        }),
    };
    let mut selection = session.selection().clone();
    clicked_node(&mut selection, objects_of(session), node, is_extending);
    change(session, owner, selection);
}

/// Keeps `drag` going this frame; `None` once it ended.
fn dragged(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    rect: Rect,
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
            if let Some(graph) = objects_of(session) {
                selecting.boxed_objects.extend(
                    selecting
                        .boxed
                        .iter()
                        .copied()
                        .filter(|&node| is_object(graph, node)),
                );
            }
            let mut selection = session.selection().clone();
            boxed_nodes(&mut selection, &selecting.boxed, is_extending);
            if !selecting.boxed_objects.is_empty() {
                boxed(&mut selection, &selecting.boxed_objects, is_extending);
            }
            change(session, owner, selection);
            None
        }
        Drag::Move {
            mut follow,
            is_modal,
            moved,
        } => {
            // Ended elsewhere (the editor closed or showing another kind, a copy of its view):
            // nothing more to follow.
            if session.owner() != Some(owner) {
                return None;
            }
            let mut end = if is_modal || is_held {
                ui.operation()
            } else {
                None
            };
            // G goes on until a click.
            if is_modal
                && end.is_none()
                && ui.button_press_position(PointerButton::Primary).is_some()
            {
                end = Some(OperationEnd::Confirmed);
            }
            match end {
                Some(OperationEnd::Cancelled) => {
                    session.cancel(owner);
                    return None;
                }
                Some(OperationEnd::Confirmed) => {
                    session.commit(owner);
                    return None;
                }
                None if !is_modal && !is_held => {
                    session.commit(owner);
                    return None;
                }
                None => {}
            }
            follow.follow(ui, rect);
            let now = follow.now() - follow.start();
            if now != moved {
                place(view, (session, owner), now);
            }
            Some(Drag::Move {
                follow,
                is_modal,
                moved: now,
            })
        }
    }
}

/// Begins a move of the selected nodes following `follow`, as `owner`'s gesture: dragged from
/// `node`, selected first when it is not, or with G (`is_modal`). `None` when nothing is to
/// move or another editor's gesture is in progress.
fn begin_move(
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    node: Option<NodeId>,
    follow: Follow,
    is_modal: bool,
) -> Option<Drag> {
    session.begin(owner, MOVE_NODES).ok()?;
    // The camera stays as it is: the nodes follow the pointer at one scale.
    view.navigation.stop();
    if let Some(node) = node.filter(|&node| !session.selection().contains_node(node)) {
        let mut selection = session.selection().clone();
        clicked_node(&mut selection, objects_of(session), Some(node), false);
        change(session, owner, selection);
    }
    let held = &mut view.selecting.held;
    held.clear();
    let graph = session.document().graph();
    for &node in session.selection().nodes() {
        // Where it lies: its own place, or where the layout put it.
        let laid = view
            .shapes
            .rect(node)
            .map(|rect| Point::new(f64::from(rect.min.x), f64::from(rect.min.y)));
        let place = graph.node(node).and_then(|node| node.position).or(laid);
        if let Some(place) = place {
            held.push((node, place));
        }
    }
    if held.is_empty() {
        session.cancel(owner);
        return None;
    }
    // A drag went some way already: the nodes catch up in the next frame.
    Some(Drag::Move {
        follow,
        is_modal,
        moved: Vec2::ZERO,
    })
}

/// Puts the nodes a move holds where the pointer's motion `moved`, in the editor's units, takes
/// them, in `owner`'s gesture.
fn place(view: &mut View, (session, owner): (&mut Session, Owner), moved: Vec2) {
    let zoom = view.camera.zoom;
    let motion = Vector::new(f64::from(moved.x) / zoom, f64::from(moved.y) / zoom);
    let selecting = &mut view.selecting;
    selecting.places.clear();
    selecting.places.extend(
        selecting
            .held
            .iter()
            .map(|&(node, began)| (node, Some(began + motion))),
    );
    if let Some(document) = session.gesture(owner)
        && let Err(error) = ops::place_nodes(document, &selecting.places)
    {
        koebi_core::warn!("nodes could not be moved: {error:?}");
    }
}

/// What a click on `node` (or on nothing) does to `selection`, Shift held when `is_extending`:
/// the node alone selected and active, made active when selected, or toggled; nothing
/// deselects every node. Where objects follow their nodes, in `objects`' graph, an object's
/// node clicks its object as the Viewport does, or under Shift selects it, active, or deselects
/// it as the node.
fn clicked_node(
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

/// The graph whose objects follow their nodes in `session`: in Object mode only, where the
/// Viewport selects objects. In Edit and Line Mark modes, the objects edited, their points and
/// their marks stay as they are.
fn objects_of(session: &Session) -> Option<&Graph> {
    (session.mode() == Mode::Object).then(|| session.document().graph())
}

/// Whether `node` of `graph` is an object's: a path, a group or an instance.
fn is_object(graph: &Graph, node: NodeId) -> bool {
    graph.node(node).is_some_and(
        |node| matches!(node.kind(), KindRef::Static(kind) if kind.family == Family::Object),
    )
}

/// Makes `selection` the session's, as `owner`'s step.
fn change(session: &mut Session, owner: Owner, selection: Selection) {
    // Another editor's gesture keeps the selection as it is.
    if session.select(owner, selection).is_err() {
        koebi_core::debug!("a selection waits for another editor's change");
    }
}

/// The point of the graph under `at`, in the editor's units, in graph units.
fn to_graph(view: &View, rect: Rect, at: Vec2) -> Vec2 {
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
