//! Moving the Node Graph's selected nodes (#405), as the Viewport's Select tool moves objects: a
//! drag from a node moves them with it, the node selected first when it is not; **G** moves them
//! with the pointer until a click or Enter. The pointer wraps in the canvas and goes a tenth as
//! far under Shift ([`Follow`]); Escape or the right button puts everything back. A move places
//! the nodes it moves (ADR 0028, *Placement*): one undo step, *Move Nodes*, which holds the
//! selection the drag made. A node added from the Add menu ([`super::adding`]) follows the
//! pointer the same way, in a step of its own, *Add Node*, that Escape undoes whole.

use koebi_core::input::Key;
use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{KindRef, NodeId, Session, ops};
use koebi_geom::{Point, Vector};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{OPERATION, OperationEnd, PointerButton, Ui, VirtualCursor};

use super::select::{change, clicked_node, objects_of};
use super::{NODE_GRAPH, View};
use crate::editors::pointer::Follow;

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

/// The name of the undo step that adds a node ([`super::adding`]).
const ADD_NODE: &str = n_!("Add Node");

/// What a move keeps from frame to frame besides its state: the nodes it holds and where it puts
/// them, reused from move to move.
#[derive(Clone, Debug, Default)]
pub(super) struct Held {
    /// The nodes it holds, each with where it began, in graph units.
    nodes: Vec<(NodeId, Point)>,
    /// Where it puts them, asked of the document each frame it moves.
    places: Vec<(NodeId, Option<Point>)>,
}

/// A move of the nodes held, following the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Move {
    follow: Follow,
    /// For G, which goes on until a click.
    is_modal: bool,
    /// The motion applied last, in the editor's units.
    moved: Vec2,
}

impl Move {
    /// The cursor it draws, wrapped in the canvas.
    pub(super) fn cursor(&self) -> VirtualCursor {
        self.follow.cursor()
    }
}

/// Begins a move of the selected nodes following `follow`, as `owner`'s gesture: dragged from
/// `node`, selected first when it is not, or with G (`is_modal`). `None` when nothing is to
/// move or another editor's gesture is in progress.
pub(super) fn begin(
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    node: Option<NodeId>,
    follow: Follow,
    is_modal: bool,
) -> Option<Move> {
    session.begin(owner, MOVE_NODES).ok()?;
    // The camera stays as it is: the nodes follow the pointer at one scale.
    view.navigation.stop();
    if let Some(node) = node.filter(|&node| !view.selection(session).contains_node(node)) {
        let mut selection = view.own_selection(session);
        clicked_node(
            &mut selection,
            objects_of(session, &view.path),
            Some(node),
            false,
        );
        change(session, owner, selection);
    }
    let graph = view.graph(session.document());
    let selected = view.selection(session).nodes();
    let held = &mut view.selecting.held.nodes;
    held.clear();
    for &node in selected {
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
    Some(Move {
        follow,
        is_modal,
        moved: Vec2::ZERO,
    })
}

/// Begins adding a node of `kind` (a kind of the application, or a use of one of the document's
/// node groups) with its top-left corner at `corner`, in graph units, as
/// `owner`'s gesture in the editor's `rect`: selected alone and active, its object too in Object
/// mode, then following the pointer from `follow` until a click or Enter, as G moves nodes.
/// Escape or the right button removes it again; one undo step, *Add Node*. `None` when another
/// editor's gesture is in progress.
pub(super) fn add(
    ui: &mut Ui<'_>,
    (view, rect): (&mut View, Rect),
    (session, owner): (&mut Session, Owner),
    (kind, corner): (KindRef, Point),
    mut follow: Follow,
) -> Option<Move> {
    if session.begin(owner, ADD_NODE).is_err() {
        koebi_core::debug!("a node's adding waits for another editor's gesture");
        return None;
    }
    view.navigation.stop();
    let added = session.gesture(owner).map(|document| {
        let node = document.add_node_in(&view.path, kind.clone())?;
        ops::place_nodes(document, &view.path, &[(node, Some(corner))])?;
        Ok::<_, ops::OpError>(node)
    });
    let node = match added {
        Some(Ok(node)) => node,
        Some(Err(error)) => {
            koebi_core::warn!("a node of {} could not be added: {error:?}", kind.id());
            session.cancel(owner);
            return None;
        }
        None => {
            session.cancel(owner);
            return None;
        }
    };
    let mut selection = view.own_selection(session);
    clicked_node(
        &mut selection,
        objects_of(session, &view.path),
        Some(node),
        false,
    );
    change(session, owner, selection);
    let held = &mut view.selecting.held.nodes;
    held.clear();
    held.push((node, corner));
    // Followed from this frame on, as G is, its keys first from the next one: what ended the
    // menu's choice does not end the adding.
    follow.follow(ui, rect);
    ui.grab(OPERATION);
    Some(Move {
        follow,
        is_modal: true,
        moved: Vec2::ZERO,
    })
}

/// Keeps `moving` going this frame in the editor's `rect`, as `owner`'s gesture; `None` once it
/// ended, committed or cancelled.
pub(super) fn moved(
    ui: &mut Ui<'_>,
    view: &mut View,
    (session, owner): (&mut Session, Owner),
    rect: Rect,
    moving: Move,
) -> Option<Move> {
    let Move {
        mut follow,
        is_modal,
        moved,
    } = moving;
    // Ended elsewhere (the editor closed or showing another kind, a copy of its view): nothing
    // more to follow.
    if session.owner() != Some(owner) {
        return None;
    }
    let is_held = ui.input().is_button_down(PointerButton::Primary);
    let mut end = if is_modal || is_held {
        ui.operation()
    } else {
        None
    };
    // G goes on until a click.
    if is_modal && end.is_none() && ui.button_press_position(PointerButton::Primary).is_some() {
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
    Some(Move {
        follow,
        is_modal,
        moved: now,
    })
}

/// Puts the nodes a move holds where the pointer's motion `moved`, in the editor's units, takes
/// them, in `owner`'s gesture.
fn place(view: &mut View, (session, owner): (&mut Session, Owner), moved: Vec2) {
    let zoom = view.camera.zoom;
    let motion = Vector::new(f64::from(moved.x) / zoom, f64::from(moved.y) / zoom);
    let held = &mut view.selecting.held;
    held.places.clear();
    held.places.extend(
        held.nodes
            .iter()
            .map(|&(node, began)| (node, Some(began + motion))),
    );
    if let Some(document) = session.gesture(owner)
        && let Err(error) = ops::place_nodes(document, &view.path, &held.places)
    {
        koebi_core::warn!("nodes could not be moved: {error:?}");
    }
}
