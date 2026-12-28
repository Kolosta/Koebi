//! What the pointer finds of the nodes' sockets, for linking them ([`super::super::linking`]): the
//! socket a press lands on ([`Shapes::socket_at`]), which starts a link, and the socket a dragged
//! link would end on ([`Shapes::target_at`]).
//!
//! - **A press** finds a socket within a reach of it, outside its node and inside no farther
//!   than the node's padding, short of its labels and fields. On an input taking several links,
//!   it finds the end nearest the pointer.
//! - **A drop** finds the socket of the row under the pointer, on the side the link ends on,
//!   across the whole node and a reach beyond its edges: a link aims at a row, not a dot. On an
//!   input taking several links, it goes between the ends around the pointer.
//!
//! The node on top comes first, as the pointer finds nodes ([`Shapes::node_at`]); one whose box
//! lies under the pointer hides those below it, its reach beyond its edges none.

use koebi_core::{Rect, Vec2};
use koebi_doc::{Graph, LinkId, NodeId, Selection, SocketRef};

use super::Shapes;
use crate::editors::node_graph::rows::{self, Row};
use crate::editors::node_graph::style::Style;

/// A socket a press found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editors::node_graph) enum Socket {
    /// An output.
    Output(SocketRef),
    /// An input, and the link whose end lies nearest the pointer, if one enters it.
    Input {
        /// The input.
        socket: SocketRef,
        /// The link whose end lies nearest the pointer.
        link: Option<LinkId>,
    },
}

impl Socket {
    /// The node it lies on.
    pub(in crate::editors::node_graph) const fn node(&self) -> NodeId {
        match *self {
            Self::Output(socket) | Self::Input { socket, .. } => socket.node,
        }
    }
}

/// The side of its nodes a link ends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editors::node_graph) enum Side {
    /// Their inputs, on their left edges.
    Input,
    /// Their outputs, on their right edges.
    Output,
}

/// Where a dragged link would end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::editors::node_graph) struct Target {
    /// The socket.
    pub(in crate::editors::node_graph) socket: SocketRef,
    /// Where the link's end lies, in graph units: on the socket, or between an input's ends,
    /// where it would go.
    pub(in crate::editors::node_graph) at: Vec2,
    /// Its place among the socket's links, the one being moved left out.
    pub(in crate::editors::node_graph) position: usize,
}

/// What a dragged link ends on: the `side` of its nodes, but those of `held`'s, the node it
/// leaves; `detached`, the link being moved, if it is one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editors::node_graph) struct Aim {
    /// The side of the nodes it ends on.
    pub(in crate::editors::node_graph) side: Side,
    /// The node it leaves, whose sockets do not take it.
    pub(in crate::editors::node_graph) held: NodeId,
    /// The link it moves, left out of its input's ends.
    pub(in crate::editors::node_graph) detached: Option<LinkId>,
}

impl Shapes {
    /// The socket at `point`, in graph units, of the node on top there as `selection` stacks
    /// them: within `reach` of the socket, and inside the node no farther than its padding. An
    /// input's link is the one of `graph` whose end lies nearest.
    pub(in crate::editors::node_graph) fn socket_at(
        &self,
        point: Vec2,
        (graph, selection): (&Graph, &Selection),
        reach: f32,
        style: &Style,
    ) -> Option<Socket> {
        for at in self.stacked(selection) {
            let rect = Rect::from_origin_size(self.places[at], self.nodes[at].size);
            if !rect.inset(-reach).contains(point) {
                continue;
            }
            if let Some(socket) = self.socket_of(at, point, graph, reach, style) {
                return Some(socket);
            }
            // Under the pointer, it hides those below it.
            if rect.contains(point) {
                return None;
            }
        }
        None
    }

    /// The socket of the shape at `at` that a press at `point`, in graph units, finds within
    /// `reach` (see [`Self::socket_at`]).
    fn socket_of(
        &self,
        at: usize,
        point: Vec2,
        graph: &Graph,
        reach: f32,
        style: &Style,
    ) -> Option<Socket> {
        let inside = reach.min(style.padding);
        let rect = Rect::from_origin_size(self.places[at], self.nodes[at].size);
        let node = self.nodes[at].node;
        let is_right = (rect.max.x - inside..=rect.max.x + reach).contains(&point.x);
        let is_left = (rect.min.x - reach..=rect.min.x + inside).contains(&point.x);
        self.laid_rows(at, style).find_map(|(row, top, _)| {
            if is_right
                && let Some(output) = output_of(row)
                && (point.y - (top + style.row_height * 0.5)).abs() <= reach
            {
                return Some(Socket::Output(SocketRef::new(node, output)));
            }
            let Row::Input { input, ends, .. } = row else {
                return None;
            };
            let band = rows::band(&row, style);
            let first = rows::slot(top, band, ends, 0, style);
            let last = rows::slot(top, band, ends, ends.saturating_sub(1), style);
            if !is_left || point.y < first - reach || point.y > last + reach {
                return None;
            }
            // The end nearest the pointer, a slot apart from the next.
            let step = style.socket_size + style.multi_gap;
            #[allow(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a few links' ends, clamped"
            )]
            let order = ((point.y - first) / step).round().max(0.0) as usize;
            let socket = SocketRef::new(node, input);
            let links = graph.links_into(socket);
            let link = links.get(order.min(links.len().saturating_sub(1))).copied();
            Some(Socket::Input { socket, link })
        })
    }

    /// Where a link dragged to `point`, in graph units, would end as `aim` says, on the node on
    /// top there as `selection` stacks them: the socket of the row under the pointer, across the
    /// node and `reach` beyond its edges. On an input of `graph`, its place among the links ends
    /// as the pointer lies between them.
    pub(in crate::editors::node_graph) fn target_at(
        &self,
        point: Vec2,
        (graph, selection): (&Graph, &Selection),
        aim: Aim,
        reach: f32,
        style: &Style,
    ) -> Option<Target> {
        for at in self.stacked(selection) {
            let rect = Rect::from_origin_size(self.places[at], self.nodes[at].size);
            let grown = Rect::from_min_max(
                Vec2::new(rect.min.x - reach, rect.min.y),
                Vec2::new(rect.max.x + reach, rect.max.y),
            );
            if !grown.contains(point) {
                continue;
            }
            let target = (self.nodes[at].node != aim.held)
                .then(|| self.target_of(at, point, graph, aim, style))
                .flatten();
            // Under the pointer, it hides those below it.
            if target.is_some() || rect.contains(point) {
                return target;
            }
        }
        None
    }

    /// The socket of the shape at `at` that a link dragged to `point`, in graph units, would
    /// end on as `aim` says (see [`Self::target_at`]).
    fn target_of(
        &self,
        at: usize,
        point: Vec2,
        graph: &Graph,
        aim: Aim,
        style: &Style,
    ) -> Option<Target> {
        let (node, rect) = (
            self.nodes[at].node,
            Rect::from_origin_size(self.places[at], self.nodes[at].size),
        );
        // Rows a gap apart: each takes half of it on either side.
        let half_gap = style.row_gap * 0.5;
        self.laid_rows(at, style)
            .find(|&(_, top, height)| (top - half_gap..=top + height + half_gap).contains(&point.y))
            .and_then(|(row, top, _)| match (aim.side, row) {
                (Side::Input, Row::Input { input, ends, .. }) => {
                    let socket = SocketRef::new(node, input);
                    let band = rows::band(&row, style);
                    let slot = |order| rows::slot(top, band, ends, order, style);
                    let links = graph.links_into(socket);
                    let position = (links.iter().enumerate())
                        .filter(|&(order, &id)| Some(id) != aim.detached && slot(order) < point.y)
                        .count();
                    let y = point.y.clamp(slot(0), slot(ends.saturating_sub(1)));
                    Some(Target {
                        socket,
                        at: Vec2::new(rect.min.x, y),
                        position,
                    })
                }
                (Side::Output, row) => output_of(row).map(|output| Target {
                    socket: SocketRef::new(node, output),
                    at: Vec2::new(rect.max.x, top + style.row_height * 0.5),
                    position: 0,
                }),
                (Side::Input, Row::Output(_) | Row::Type | Row::Preview { .. }) => None,
            })
    }
}

/// The output whose socket `row` shows on the right edge, if it shows one.
const fn output_of(row: Row) -> Option<usize> {
    match row {
        Row::Output(output) => Some(output),
        Row::Input { through, .. } => through,
        Row::Type | Row::Preview { .. } => None,
    }
}
