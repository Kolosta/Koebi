//! Linking the Node Graph's sockets (#405), dragging a link from one to another:
//!
//! - **From an output**, dropped on an input, it links them (*Add Link*): the link a single
//!   input had is replaced; one taking several links takes it at the place of the drop, between
//!   the ends around the pointer.
//! - **From an input** no link enters, dropped on an output, it links them the same way.
//! - **From a linked input's end**, it takes that link: dropped on an input, the same link moves
//!   there (*Move Link*), its Merge entry with it; dropped where no socket takes it (on nothing,
//!   a header, the node it leaves), it goes (*Remove Link*), the input keeping its own value.
//! - **The loose end** snaps to the socket a drop would link: the socket of the row under the
//!   pointer, but those of the node it leaves. Types and cycles refuse nothing (ADR 0028): a
//!   link whose types do not connect, or that closes a cycle, shows in the error color once
//!   made.
//! - **Escape** or the right button ends the drag with nothing changed. Each drop is one undo
//!   step.
//!
//! A press finds a socket within a reach of it ([`socket_at`]), before the node it lies on and an
//! invalid link's tooltip: a click there still selects the node, a drag links. Far out, where
//! the headers are too small to read, sockets take no press (ADR 0041).

use koebi_core::{Rect, Vec2};
use koebi_doc::session::RunError;
use koebi_doc::{GroupId, LinkId, Session, SocketRef, ops};
use koebi_i18n::n_;
use koebi_ui::{OperationEnd, PointerButton, Ui};

use super::View;
use super::links;
use super::node::{Aim, Shapes, Side, Socket, Target};
use super::select::to_graph;
use super::style::Style;

/// The name of the undo step of a link made.
const ADD_LINK: &str = n_!("Add Link");

/// The name of the undo step of a link moved to another input.
const MOVE_LINK: &str = n_!("Move Link");

/// The name of the undo step of a link dropped on nothing.
pub(super) const REMOVE_LINK: &str = n_!("Remove Link");

/// The socket a dragged link holds, its other end following the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// An output: the link ends on an input.
    Output(SocketRef),
    /// An input: the link ends on an output.
    Input(SocketRef),
}

/// A link being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wiring {
    /// The socket it holds.
    held: Held,
    /// The link whose input end it took, if it moves one: drawn following the pointer, not
    /// where it lies.
    detached: Option<LinkId>,
    /// Where its loose end lies, in graph units: on the socket a drop would link, or under the
    /// pointer.
    end: Vec2,
    /// What a drop would link.
    target: Option<Target>,
}

impl Wiring {
    /// The link it moves, if it moves one.
    pub(super) const fn detached(&self) -> Option<LinkId> {
        self.detached
    }

    /// Where its loose end lies, in graph units.
    #[cfg(test)]
    pub(super) const fn end(&self) -> Vec2 {
        self.end
    }
}

/// How near a socket a press or a drop finds it, in graph units, at `zoom`: half its size, and
/// half its size on screen besides.
pub(super) fn reach(style: &Style, zoom: f64) -> f32 {
    #[allow(clippy::cast_possible_truncation, reason = "a zoom within its range")]
    let zoom = zoom as f32;
    style.socket_size * 0.5 * (1.0 + 1.0 / zoom.max(f32::EPSILON))
}

/// The socket of `session`'s graph a press at `point`, in graph units, would find in `view`:
/// none far out, where the headers are too small to read.
pub(super) fn socket_at(
    ui: &Ui<'_>,
    view: &View,
    session: &Session,
    point: Vec2,
    style: &Style,
) -> Option<Socket> {
    #[allow(clippy::cast_possible_truncation, reason = "a zoom within its range")]
    let zoom = view.camera.zoom as f32;
    // Where a header is too small to read, a socket is a target no one aims at: a press there
    // selects or moves its node (ADR 0041).
    if style.header_height * zoom < ui.styles().zoom.readable_size {
        return None;
    }
    let shown = (view.graph(session.document()), view.selection(session));
    let reach = reach(style, view.camera.zoom);
    view.shapes.socket_at(point, shown, reach, style)
}

/// Begins dragging a link from `socket` of the graph `view` shows, its loose end at `end`, in
/// graph units. `None` when the link it would take is gone.
pub(super) fn begin(
    socket: Socket,
    (view, session): (&View, &Session),
    end: Vec2,
) -> Option<Wiring> {
    let graph = view.graph(session.document());
    let (held, detached) = match socket {
        Socket::Output(output) => (Held::Output(output), None),
        Socket::Input {
            link: Some(link), ..
        } => (Held::Output(graph.link_of(link)?.from), Some(link)),
        Socket::Input { socket, link: None } => (Held::Input(socket), None),
    };
    Some(Wiring {
        held,
        detached,
        end,
        target: None,
    })
}

/// Keeps `wiring` going this frame in the editor's `rect`: its loose end follows the pointer,
/// and a drop links what it says, as one step. `None` once it ended.
pub(super) fn wired(
    ui: &mut Ui<'_>,
    view: &View,
    session: &mut Session,
    (rect, style): (Rect, &Style),
    mut wiring: Wiring,
) -> Option<Wiring> {
    let is_held = ui.input().is_button_down(PointerButton::Primary);
    // The release ends the drag without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    let end = if is_held { ui.operation() } else { None };
    if end == Some(OperationEnd::Cancelled) || !holds(&wiring, view, session) {
        return None;
    }
    if let Some(pointer) = ui.pointer() {
        aim(view, session, (rect, pointer), style, &mut wiring);
    }
    if is_held && end.is_none() {
        ui.hold_pointer();
        return Some(wiring);
    }
    dropped(session, &view.path, &wiring);
    None
}

/// Draws the link `wiring` drags, between the socket it holds, laid out in `shapes`, and its
/// loose end, in graph units.
pub(super) fn draw(ui: &mut Ui<'_>, wiring: &Wiring, shapes: &Shapes, style: &Style) {
    let (from, to) = match wiring.held {
        Held::Output(output) => (
            shapes.output(output.node, output.index, style),
            Some(wiring.end),
        ),
        Held::Input(input) => (
            Some(wiring.end),
            shapes.input(input.node, input.index, 0, style),
        ),
    };
    if let (Some(from), Some(to)) = (from, to) {
        let curve = links::curve(from, to, style.gaps[0]);
        links::push(ui, &curve, style.link, style, None);
    }
}

/// Whether what `wiring` holds is still in the graph `view` shows: an undo or another editor
/// may have taken it away.
fn holds(wiring: &Wiring, view: &View, session: &Session) -> bool {
    let graph = view.graph(session.document());
    let (Held::Output(socket) | Held::Input(socket)) = wiring.held;
    graph.node(socket.node).is_some()
        && wiring
            .detached
            .is_none_or(|link| graph.link_of(link).is_some())
}

/// Puts the loose end of `wiring` on the socket under `pointer`, in the editor's `rect`, that a
/// drop would link, or under the pointer when none would.
fn aim(
    view: &View,
    session: &Session,
    (rect, pointer): (Rect, Vec2),
    style: &Style,
    wiring: &mut Wiring,
) {
    let point = to_graph(view, rect, pointer);
    let (side, held) = match wiring.held {
        Held::Output(socket) => (Side::Input, socket.node),
        Held::Input(socket) => (Side::Output, socket.node),
    };
    let aim = Aim {
        side,
        held,
        detached: wiring.detached,
    };
    let shown = (view.graph(session.document()), view.selection(session));
    let reach = reach(style, view.camera.zoom);
    wiring.target = view.shapes.target_at(point, shown, aim, reach, style);
    wiring.end = wiring.target.map_or(point, |target| target.at);
}

/// Links what `wiring` says, dropped where it aims, in the graph at `path`, as one step of
/// `session`.
fn dropped(session: &mut Session, path: &[GroupId], wiring: &Wiring) {
    let done = match (wiring.held, wiring.detached, wiring.target) {
        (Held::Output(from), None, Some(target)) => session.run(ADD_LINK, |document| {
            ops::link_into(document, path, from, target.socket, target.position).map(|_| ())
        }),
        (Held::Input(to), None, Some(target)) => session.run(ADD_LINK, |document| {
            ops::link_into(document, path, target.socket, to, usize::MAX).map(|_| ())
        }),
        (Held::Output(_), Some(link), Some(target)) => session.run(MOVE_LINK, |document| {
            ops::move_link(document, path, link, target.socket, target.position).map(|_| ())
        }),
        (Held::Output(_), Some(link), None) => session.run(REMOVE_LINK, |document| {
            ops::remove_links(document, path, &[link]).map(|_| ())
        }),
        // Nothing to link: dropped on nothing from a socket, or no link to move from an input.
        (_, None, None) | (Held::Input(_), Some(_), _) => return,
    };
    match done {
        Ok(()) => {}
        Err(RunError::Busy(_)) => {
            koebi_core::debug!("a link waits for another editor's gesture");
        }
        Err(RunError::Failed(error)) => {
            koebi_core::warn!("the link could not change: {error:?}");
        }
    }
}
